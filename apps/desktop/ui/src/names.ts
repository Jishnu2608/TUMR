// MATE-170: what the owner calls a project, and which icon it has. Learned from every answer that
// lists the projects (`home.summary`), so that all pages show the same.
interface Listed { path: string; name?: string | null; icon?: string | null }
const key = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
const known = new Map<string, Listed>();

export const learn = (all: Listed[]): void => all.forEach((r) => known.set(key(r.path), r));
export const folderName = (path: string): string => path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || path;
/** Its own name, else its folder's. */
export const projectName = (path: string): string => known.get(key(path))?.name || folderName(path);
/** Changes with the picture; empty: no icon of its own. */
export const iconMark = (path: string): string => known.get(key(path))?.icon ?? "";
