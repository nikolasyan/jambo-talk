import { mount } from "svelte";

// Fontes do Jambo, embutidas no app pra funcionar sem internet.
import "@fontsource/outfit/700.css";
import "@fontsource/outfit/800.css";
import "@fontsource/nunito-sans/400.css";
import "@fontsource/nunito-sans/600.css";
import "@fontsource/nunito-sans/700.css";
import "./app.css";

import App from "./App.svelte";

mount(App, { target: document.getElementById("app")! });
