import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";
import App from "./App";
import { applyAccent, storedAccent } from "./lib/accent";

// Paint the remembered accent before the first render (config loads async).
applyAccent(storedAccent());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
