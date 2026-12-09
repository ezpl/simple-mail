/** Up to two initials: the first letters of the name's first two words, else the address's first letter, else ''. */
export function initialsOf(name: string, address = ''): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length > 0) return words.map((w) => w[0]).join('').slice(0, 2).toUpperCase();
  return address.trim().slice(0, 1).toUpperCase();
}
