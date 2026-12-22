import { mount } from "svelte";

// Fontes do Jambo, embutidas no app pra funcionar sem internet.
import "@fontsource/outfit/700.css";
import "@fontsource/outfit/800.css";
import "@fontsource/nunito-sans/400.css";
import "@fontsource/nunito-sans/600.css";
import "@fontsource/nunito-sans/700.css";
import "./app.css";

import App from "./App.svelte";
import { alerts } from "./lib/alerts.svelte";
import { forwardLogs } from "./lib/api";

// Avisos e erros da tela também vão pro log em arquivo. O que ninguém tratou vira aviso.
forwardLogs(() => alerts.show("unexpected"));

// Os botões laterais do mouse são "voltar" e "avançar" pro navegador por
// dentro do app. Aqui eles só servem de tecla do apertar pra falar.
for (const type of ["mouseup", "auxclick"] as const) {
  window.addEventListener(type, (e) => {
    if (e.button === 3 || e.button === 4) e.preventDefault();
  });
}

mount(App, { target: document.getElementById("app")! });
