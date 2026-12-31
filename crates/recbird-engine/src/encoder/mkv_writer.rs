use anyhow::Result;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// Minimal, crash-resilient Matroska (.mkv) muxer for H.264 (`V_MPEG4/ISO/AVC`).
/// Periodically flushes Clusters so killing the process mid-recording leaves a playable file.
pub struct MkvMuxer {
    writer: BufWriter<File>,
    width: u32,
    height: u32,
    display_width: u32,
    display_height: u32,
    has_audio: bool,
    sps: Option<Vec<u8>>,
    pps: Option<Vec<u8>>,
    header_written: bool,
    segment_data_start: u64,
    segment_size_pos: u64,
    duration_pos: u64,
    current_cluster_ts_ms: Option<i64>,
    cluster_buf: Vec<u8>,
    pending_audio: Vec<(Vec<u8>, i64, u8)>,
    last_pts_ms: i64,
    bytes_written: u64,
}

impl MkvMuxer {
    pub fn create(
        path: &Path,
        width: u32,
        height: u32,
        display_width: u32,
        display_height: u32,
        has_audio: bool,
    ) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = File::create(path)?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);

        // Write EBML header immediately
        let ebml = build_ebml_header();
        writer.write_all(&ebml)?;

        Ok(Self {
            writer,
            width,
            height,
            display_width,
            display_height,
            has_audio,
            sps: None,
            pps: None,
            header_written: false,
            segment_data_start: 0,
            segment_size_pos: 0,
            duration_pos: 0,
            current_cluster_ts_ms: None,
            cluster_buf: Vec::with_capacity(256 * 1024),
            pending_audio: Vec::new(),
            last_pts_ms: 0,
            bytes_written: ebml.len() as u64,
        })
    }

    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    pub fn write_h264_packet(&mut self, annex_b: &[u8], pts_100ns: i64, is_keyframe: bool) -> Result<()> {
        let nalus = split_annex_b_nalus(annex_b);
        let mut avcc_payload = Vec::with_capacity(annex_b.len());

        for nalu in &nalus {
            if nalu.is_empty() {
                continue;
            }
            let nalu_type = nalu[0] & 0x1F;
            if nalu_type == 7 && self.sps.is_none() {
                self.sps = Some(nalu.to_vec());
            } else if nalu_type == 8 && self.pps.is_none() {
                self.pps = Some(nalu.to_vec());
            } else if nalu_type != 9 {
                let len = (nalu.len() as u32).to_be_bytes();
                avcc_payload.extend_from_slice(&len);
                avcc_payload.extend_from_slice(nalu);
            }
        }

        if !self.header_written {
            if let (Some(sps), Some(pps)) = (self.sps.clone(), self.pps.clone()) {
                self.write_segment_header(&sps, &pps)?;
                self.header_written = true;
            } else {
                // Wait until we see SPS/PPS before writing Tracks
                return Ok(());
            }
        }

        if avcc_payload.is_empty() {
            return Ok(());
        }

        let pts_ms = (pts_100ns / 10_000).max(0);
        self.last_pts_ms = self.last_pts_ms.max(pts_ms);

        // Start a new Cluster at keyframes or if current cluster spans > 1.5s
        let need_new_cluster = match self.current_cluster_ts_ms {
            None => true,
            Some(c_ts) => (is_keyframe && pts_ms - c_ts >= 1000) || (pts_ms - c_ts >= 30_000),
        };

        if need_new_cluster {
            self.flush_cluster()?;
            self.current_cluster_ts_ms = Some(pts_ms);
        }

        let cluster_ts = self.current_cluster_ts_ms.unwrap_or(0);
        let rel_ts = (pts_ms - cluster_ts).clamp(i16::MIN as i64, i16::MAX as i64) as i16;

        // SimpleBlock: TrackNumber (1 = 0x81), Timecode (i16 BE), Flags (0x80 if keyframe else 0x00)
        let block_len = 4 + avcc_payload.len();
        self.cluster_buf.push(0xA3); // SimpleBlock ID
        write_vint_size(&mut self.cluster_buf, block_len as u64);
        self.cluster_buf.push(0x81); // Track 1
        self.cluster_buf.extend_from_slice(&rel_ts.to_be_bytes());
        self.cluster_buf.push(if is_keyframe { 0x80 } else { 0x00 });
        self.cluster_buf.extend_from_slice(&avcc_payload);

        if !self.pending_audio.is_empty() {
            let pending = std::mem::take(&mut self.pending_audio);
            for (pcm, a_pts, trk) in pending {
                self.write_audio_pcm(&pcm, a_pts, trk)?;
            }
        }

        Ok(())
    }

    pub fn write_audio_pcm(&mut self, pcm_le: &[u8], pts_100ns: i64, track_num: u8) -> Result<()> {
        if pcm_le.is_empty() || !self.has_audio {
            return Ok(());
        }
        if !self.header_written {
            // Buffer early audio chunks until the first keyframe writes the MKV Tracks header
            if self.pending_audio.len() < 64 {
                self.pending_audio.push((pcm_le.to_vec(), pts_100ns, track_num));
            }
            return Ok(());
        }
        let pts_ms = (pts_100ns / 10_000).max(0);
        self.last_pts_ms = self.last_pts_ms.max(pts_ms);

        if self.current_cluster_ts_ms.is_none() {
            self.current_cluster_ts_ms = Some(pts_ms);
        }
        let cluster_ts = self.current_cluster_ts_ms.unwrap_or(0);
        let rel_ts = (pts_ms - cluster_ts).clamp(i16::MIN as i64, i16::MAX as i64) as i16;

        let block_len = 4 + pcm_le.len();
        self.cluster_buf.push(0xA3); // SimpleBlock ID
        write_vint_size(&mut self.cluster_buf, block_len as u64);
        self.cluster_buf.push(0x80 | (track_num & 0x7F));
        self.cluster_buf.extend_from_slice(&rel_ts.to_be_bytes());
        self.cluster_buf.push(0x80); // keyframe
        self.cluster_buf.extend_from_slice(pcm_le);
        Ok(())
    }

    pub fn finalize(&mut self) -> Result<()> {
        self.flush_cluster()?;
        if self.header_written {
            self.writer.flush()?;
            let end_pos = self.writer.stream_position()?;
            let segment_size = end_pos.saturating_sub(self.segment_data_start);

            // Patch Segment size (8-byte VINT)
            self.writer.seek(SeekFrom::Start(self.segment_size_pos))?;
            let size_vint = encode_8byte_vint(segment_size);
            self.writer.write_all(&size_vint)?;

            // Patch Duration (float64 in ms)
            self.writer.seek(SeekFrom::Start(self.duration_pos))?;
            self.writer.write_all(&(self.last_pts_ms as f64).to_be_bytes())?;

            self.writer.seek(SeekFrom::End(0))?;
        }
        self.writer.flush()?;
        Ok(())
    }

    fn write_segment_header(&mut self, sps: &[u8], pps: &[u8]) -> Result<()> {
        // Segment ID: 0x18 0x53 0x80 0x67, followed by unknown/placeholder 8-byte size
        self.writer.write_all(&[0x18, 0x53, 0x80, 0x67])?;
        self.segment_size_pos = self.writer.stream_position()?;
        // Unknown size VINT (0x01FFFFFFFFFFFFFF) so even before finalize it's valid Matroska!
        self.writer.write_all(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF])?;
        self.segment_data_start = self.writer.stream_position()?;

        // Info element
        let mut info = Vec::new();
        // TimecodeScale = 1_000_000 ns (1 ms)
        push_uint_elem(&mut info, &[0x2A, 0xD7, 0xB1], 1_000_000);
        push_str_elem(&mut info, &[0x4D, 0x80], "Recbird");
        push_str_elem(&mut info, &[0x57, 0x41], "Recbird MkvMuxer");
        // Duration placeholder (8-byte float64)
        let dur_rel_offset = info.len() + 3; // ID (2) + size (1)
        info.extend_from_slice(&[0x44, 0x89, 0x88]);
        info.extend_from_slice(&0.0f64.to_be_bytes());

        let mut info_elem = Vec::new();
        info_elem.extend_from_slice(&[0x15, 0x49, 0xA9, 0x66]);
        write_vint_size(&mut info_elem, info.len() as u64);
        self.duration_pos = self.segment_data_start + info_elem.len() as u64 + dur_rel_offset as u64;
        info_elem.extend_from_slice(&info);
        self.writer.write_all(&info_elem)?;

        // Tracks element
        let avcc = build_avcc(sps, pps);
        let mut colour = Vec::new();
        push_uint_elem(&mut colour, &[0x55, 0xB1], 1); // MatrixCoefficients = BT.709
        push_uint_elem(&mut colour, &[0x55, 0xB7], 1); // ChromaSitingHorz = Left
        push_uint_elem(&mut colour, &[0x55, 0xB8], 2); // ChromaSitingVert = Half
        push_uint_elem(&mut colour, &[0x55, 0xB9], 1); // Range = Limited (16-235)
        push_uint_elem(&mut colour, &[0x55, 0xBB], 1); // TransferCharacteristics = BT.709
        push_uint_elem(&mut colour, &[0x55, 0xBC], 1); // Primaries = BT.709

        let mut video = Vec::new();
        push_uint_elem(&mut video, &[0xB0], self.width as u64); // PixelWidth
        push_uint_elem(&mut video, &[0xBA], self.height as u64); // PixelHeight
        push_uint_elem(&mut video, &[0x54, 0xB0], self.display_width as u64); // DisplayWidth
        push_uint_elem(&mut video, &[0x54, 0xBA], self.display_height as u64); // DisplayHeight
        push_bytes_elem(&mut video, &[0x55, 0xB0], &colour); // Colour

        let mut track_entry = Vec::new();
        push_uint_elem(&mut track_entry, &[0xD7], 1); // TrackNumber = 1
        push_uint_elem(&mut track_entry, &[0x73, 0xC5], 1); // TrackUID = 1
        push_uint_elem(&mut track_entry, &[0x83], 1); // TrackType = 1 (Video)
        push_str_elem(&mut track_entry, &[0x86], "V_MPEG4/ISO/AVC");
        push_bytes_elem(&mut track_entry, &[0x63, 0xA2], &avcc); // CodecPrivate
        push_bytes_elem(&mut track_entry, &[0xE0], &video); // Video

        let mut tracks_body = Vec::new();
        push_bytes_elem(&mut tracks_body, &[0xAE], &track_entry); // TrackEntry (Video)

        if self.has_audio {
            let mut audio_info = Vec::new();
            // SamplingFrequency (48000.0 f64) ID 0xB5
            audio_info.extend_from_slice(&[0xB5, 0x88]);
            audio_info.extend_from_slice(&48_000.0f64.to_be_bytes());
            push_uint_elem(&mut audio_info, &[0x9F], 2); // Channels = 2
            push_uint_elem(&mut audio_info, &[0x62, 0x64], 16); // BitDepth = 16

            let mut audio_entry = Vec::new();
            push_uint_elem(&mut audio_entry, &[0xD7], 2); // TrackNumber = 2
            push_uint_elem(&mut audio_entry, &[0x73, 0xC5], 2); // TrackUID = 2
            push_uint_elem(&mut audio_entry, &[0x83], 2); // TrackType = 2 (Audio)
            push_str_elem(&mut audio_entry, &[0x86], "A_PCM/INT/LIT");
            push_bytes_elem(&mut audio_entry, &[0xE1], &audio_info);
            push_bytes_elem(&mut tracks_body, &[0xAE], &audio_entry);
        }

        let mut tracks_elem = Vec::new();
        tracks_elem.extend_from_slice(&[0x16, 0x54, 0xAE, 0x6B]);
        write_vint_size(&mut tracks_elem, tracks_body.len() as u64);
        tracks_elem.extend_from_slice(&tracks_body);
        self.writer.write_all(&tracks_elem)?;

        self.bytes_written += (info_elem.len() + tracks_elem.len() + 12) as u64;
        self.writer.flush()?;
        Ok(())
    }

    fn flush_cluster(&mut self) -> Result<()> {
        if self.cluster_buf.is_empty() {
            return Ok(());
        }
        let ts = self.current_cluster_ts_ms.unwrap_or(0).max(0) as u64;
        let mut body = Vec::with_capacity(16 + self.cluster_buf.len());
        push_uint_elem(&mut body, &[0xE7], ts); // Cluster Timecode
        body.extend_from_slice(&self.cluster_buf);
        self.cluster_buf.clear();

        let mut cluster = Vec::with_capacity(12 + body.len());
        cluster.extend_from_slice(&[0x1F, 0x43, 0xB6, 0x75]); // Cluster ID
        write_vint_size(&mut cluster, body.len() as u64);
        cluster.extend_from_slice(&body);

        self.writer.write_all(&cluster)?;
        self.writer.flush()?;
        self.bytes_written += cluster.len() as u64;
        Ok(())
    }
}

fn build_ebml_header() -> Vec<u8> {
    let mut body = Vec::new();
    push_uint_elem(&mut body, &[0x42, 0x86], 1); // EBMLVersion
    push_uint_elem(&mut body, &[0x42, 0xF7], 1); // EBMLReadVersion
    push_uint_elem(&mut body, &[0x42, 0xF2], 4); // EBMLMaxIDLength
    push_uint_elem(&mut body, &[0x42, 0xF3], 8); // EBMLMaxSizeLength
    push_str_elem(&mut body, &[0x42, 0x82], "matroska"); // DocType
    push_uint_elem(&mut body, &[0x42, 0x87], 4); // DocTypeVersion
    push_uint_elem(&mut body, &[0x42, 0x85], 2); // DocTypeReadVersion

    let mut out = Vec::new();
    out.extend_from_slice(&[0x1A, 0x45, 0xDF, 0xA3]);
    write_vint_size(&mut out, body.len() as u64);
    out.extend_from_slice(&body);
    out
}

fn build_avcc(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(11 + sps.len() + pps.len());
    out.push(1); // configurationVersion
    out.push(*sps.get(1).unwrap_or(&100)); // AVCProfileIndication
    out.push(*sps.get(2).unwrap_or(&0)); // profile_compatibility
    out.push(*sps.get(3).unwrap_or(&40)); // AVCLevelIndication
    out.push(0xFF); // lengthSizeMinusOne = 3 (4 bytes)
    out.push(0xE1); // numOfSequenceParameterSets = 1
    out.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    out.extend_from_slice(sps);
    out.push(1); // numOfPictureParameterSets = 1
    out.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    out.extend_from_slice(pps);
    out
}

fn split_annex_b_nalus(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                starts.push((i, i + 3));
                i += 3;
                continue;
            } else if i + 3 < data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                starts.push((i, i + 4));
                i += 4;
                continue;
            }
        }
        i += 1;
    }

    let mut nalus = Vec::with_capacity(starts.len());
    for idx in 0..starts.len() {
        let start = starts[idx].1;
        let end = if idx + 1 < starts.len() {
            starts[idx + 1].0
        } else {
            data.len()
        };
        if start < end {
            nalus.push(&data[start..end]);
        }
    }
    nalus
}

fn write_vint_size(out: &mut Vec<u8>, val: u64) {
    if val < 0x7F {
        out.push((val as u8) | 0x80);
    } else if val < 0x3FFF {
        let v = (val as u16) | 0x4000;
        out.extend_from_slice(&v.to_be_bytes());
    } else if val < 0x1F_FFFF {
        let v = (val as u32) | 0x20_0000;
        out.extend_from_slice(&v.to_be_bytes()[1..]);
    } else if val < 0x0FFF_FFFF {
        let v = (val as u32) | 0x1000_0000;
        out.extend_from_slice(&v.to_be_bytes());
    } else {
        out.extend_from_slice(&encode_8byte_vint(val));
    }
}

fn encode_8byte_vint(val: u64) -> [u8; 8] {
    (val | 0x0100_0000_0000_0000).to_be_bytes()
}

fn push_uint_elem(out: &mut Vec<u8>, id: &[u8], val: u64) {
    out.extend_from_slice(id);
    let bytes = val.to_be_bytes();
    let first_nz = bytes.iter().position(|&b| b != 0).unwrap_or(7);
    let slice = &bytes[first_nz..];
    write_vint_size(out, slice.len() as u64);
    out.extend_from_slice(slice);
}

fn push_str_elem(out: &mut Vec<u8>, id: &[u8], s: &str) {
    push_bytes_elem(out, id, s.as_bytes());
}

fn push_bytes_elem(out: &mut Vec<u8>, id: &[u8], data: &[u8]) {
    out.extend_from_slice(id);
    write_vint_size(out, data.len() as u64);
    out.extend_from_slice(data);
}
