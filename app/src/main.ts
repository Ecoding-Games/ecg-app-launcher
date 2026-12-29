import { mount } from "svelte";
import App from "./App.svelte";
import "@fontsource/lilita-one/latin-400.css";
import "@fontsource-variable/rubik/wght.css";
import "./app.css";

export default mount(App, { target: document.getElementById("app")! });
