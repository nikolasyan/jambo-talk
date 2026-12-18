/** "Lucas", "Lucas e Bia", "Lucas, Bia e Rafa", "Lucas, Bia e mais 3". */
export function joinNames(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  if (names.length === 2) return `${names[0]} e ${names[1]}`;
  if (names.length === 3) return `${names[0]}, ${names[1]} e ${names[2]}`;
  return `${names[0]}, ${names[1]} e mais ${names.length - 2}`;
}

/** "1 pessoa", "3 pessoas". */
export function people(count: number): string {
  return count === 1 ? "1 pessoa" : `${count} pessoas`;
}
