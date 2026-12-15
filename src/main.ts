import "./styles/global.css";
import App from "./App.svelte";

// A desktop app, not a web page: no browser context menu. Left on while
// developing so the inspector stays reachable.
if (!import.meta.env.DEV) {
  document.addEventListener("contextmenu", (e) => e.preventDefault());
}

new App({ target: document.getElementById("app")! });
