/** Textos sobre a conexão usados no aviso e no diagnóstico. */

/** "3 minutos adiantado", "2 horas atrasado". Positivo é adiantado. */
export function clockOffsetText(secs: number): string {
  const side = secs > 0 ? "adiantado" : "atrasado";
  const abs = Math.abs(secs);
  const [value, one, many] =
    abs >= 86_400
      ? [abs / 86_400, "dia", "dias"]
      : abs >= 3600
        ? [abs / 3600, "hora", "horas"]
        : [abs / 60, "minuto", "minutos"];
  const n = Math.max(1, Math.round(value as number));
  return `${n} ${n === 1 ? one : many} ${side}`;
}

export const CLOCK_FIX =
  'Em Data e hora do Windows, ligue "Definir horário automaticamente" e clique em "Sincronizar agora".';
