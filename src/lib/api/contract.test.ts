/**
 * O front, o Rust e a documentação falam dos mesmos comandos e eventos? Um nome
 * trocado de um lado só não dá erro ao compilar: só falha com o app aberto.
 */
import { expect, it } from "vitest";

import docs from "../../../docs/arquitetura.md?raw";
import lib from "../../../src-tauri/src/lib.rs?raw";

const text = (files: Record<string, unknown>) => Object.values(files).join("\n");
const front = text(
  import.meta.glob(["./*.ts", "!./*.test.ts"], { eager: true, query: "?raw", import: "default" }),
);
const rust = text(import.meta.glob("../../../src-tauri/src/*.rs", { eager: true, query: "?raw", import: "default" }));

const names = (source: string, pattern: RegExp) => [...new Set([...source.matchAll(pattern)].map((m) => m[1]))].sort();
const table = (kind: string) => names(docs, new RegExp(`^\\| \`(\\w+)\` \\| ${kind} \\|`, "gm"));

it("comandos: o que o Rust oferece é o que o front chama e o que está documentado", () => {
  const offered = names(lib, /commands::(\w+),/g);
  expect(offered.length).toBeGreaterThan(20);
  expect(names(front, /invoke(?:<[^(]*>)?\(\s*"(\w+)"/g)).toEqual(offered);
  expect(table("Comando")).toEqual(offered);
});

it("eventos: o que o front escuta existe no Rust e está documentado", () => {
  const heard = names(front, /listen(?:<[^(]*>)?\(\s*"(\w+)"/g);
  expect(heard.length).toBeGreaterThan(6);
  expect(heard.filter((name) => !rust.includes(`: &str = "${name}"`))).toEqual([]);
  expect(table("Evento")).toEqual(heard);
});
