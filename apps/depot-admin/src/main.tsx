import { installImageFade } from "@patina/ui";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";

const rootElement = document.getElementById("root");
if (!rootElement) {
  throw new Error("The #root element is missing from index.html.");
}

installImageFade();

createRoot(rootElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
