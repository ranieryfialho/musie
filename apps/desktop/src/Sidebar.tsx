import { FilePlus2, HardDrive, Library, Link } from "lucide-react";

interface Props {
  page: "library" | "models" | null;
  canImport: boolean;
  onLibrary(): void;
  onModels(): void;
  onImport(): void;
  onLink(): void;
}

export function Sidebar({ page, canImport, onLibrary, onModels, onImport, onLink }: Props) {
  return (
    <nav className="sidebar" aria-label="Principal">
      <svg className="mark" viewBox="9 9 46 46" aria-hidden>
        <path d="M13 13V51M22.5 20V38M32 28V46M41.5 20V38M51 13V51" />
      </svg>
      <button
        type="button"
        title="Biblioteca"
        aria-current={page === "library" ? "page" : undefined}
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
      <button
        type="button"
        title="Modelos baixados"
        aria-current={page === "models" ? "page" : undefined}
        onClick={onModels}
      >
        <HardDrive size={19} strokeWidth={1.6} />
      </button>
    </nav>
  );
}
