import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import ClickPickOverlay from "./components/ClickPickOverlay";
import ShowUpBar from "./components/ShowUpBar";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const view = params.get("view");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {view === "picker-overlay" ? (
      <ClickPickOverlay />
    ) : view === "showup-bar" ? (
      <ShowUpBar />
    ) : (
      <App />
    )}
  </React.StrictMode>
);
