import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { Overlay } from "./app/Overlay";
import "./styles.css";

// Both windows load this bundle; the overlay window adds `?window=overlay`
// (see src-tauri/tauri.conf.json).
const isOverlay = new URLSearchParams(window.location.search).get("window") === "overlay";
if (isOverlay) document.documentElement.classList.add("overlay");

const root = document.getElementById("root");
if (!root) throw new Error("index.html is missing the #root element");

createRoot(root).render(<StrictMode>{isOverlay ? <Overlay /> : <App />}</StrictMode>);
