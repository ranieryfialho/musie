import { FilePlus2, Library, Link } from "lucide-react";

interface Props {
  inLibrary: boolean;
  canImport: boolean;
  onLibrary(): void;
  onImport(): void;
  onLink(): void;
}

export function Sidebar({ inLibrary, canImport, onLibrary, onImport, onLink }: Props) {
  return (
    <nav className="sidebar" aria-label="Principal">
      <svg className="mark" viewBox="0 0 26 20" aria-hidden>
        <path d="M2 8v4M7.5 3v14M13 6v8M18.5 1v18M24 8v4" />
      </svg>
      <button
        type="button"
        title="Biblioteca"
        aria-current={inLibrary ? "page" : undefined}
        onClick={onLibrary}
      >
        <Library size={19} strokeWidth={1.6} />
      </button>
      <button type="button" title="Adicionar arquivos" disabled={!canImport} onClick={onImport}>
        <FilePlus2 size={19} strokeWidth={1.6} />
      </button>
      <button type="button" title="Adicionar por link" disabled={!canImport} onClick={onLink}>
        <Link size={19} strokeWidth={1.6} />
      </button>
    </nav>
  );
}
