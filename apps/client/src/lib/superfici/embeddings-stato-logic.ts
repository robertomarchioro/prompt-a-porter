/**
 * Logica pura dello stato del modello di ricerca semantica (#767).
 *
 * Estratta da ImpostazioniModal.svelte e CommandPalette.svelte per essere
 * testabile senza runtime Svelte (pattern `-logic.ts` di questa cartella).
 * Il comando Tauri `embeddings_riprova` arriva per iniezione.
 *
 * I campi delle struct restituite da Rust sono snake_case (`model_id`,
 * `motivo_non_disponibile`): camelCase verrebbe ignorato in silenzio.
 */

/** Specchio di `EmbeddingsStato` in src-tauri/src/embeddings.rs. */
export type StatoEmbeddings =
  | { stato: "non_scaricato"; model_id: string; path_atteso: string }
  | { stato: "pronto"; model_id: string; path: string; size_mb: number }
  | { stato: "caricato"; model_id: string; dimensione: number }
  | {
      stato: "fallito";
      model_id: string;
      /** Motivo breve e leggibile. */
      motivo: string;
      /** Dettaglio tecnico (segnale, codice di uscita, coda di stderr). */
      dettaglio: string | null;
      /** ISO 8601 UTC. */
      quando: string;
    };

export type EsitoRiprova =
  | { kind: "ok"; stato: StatoEmbeddings }
  | { kind: "errore"; messaggio: string };

export type InvokeRiprova = () => Promise<StatoEmbeddings>;

const TITOLO_NON_DISPONIBILE = "Modello di ricerca semantica non disponibile";

/** Titolo mostrato dalla palette quando il modello non è disponibile. */
export function titoloNonDisponibile(): string {
  return TITOLO_NON_DISPONIBILE;
}

/**
 * Riga col motivo, o `null` se il backend non ne ha indicato uno.
 * Es. «Motivo: La CPU non supporta le istruzioni richieste dal modello.»
 */
export function rigaMotivo(motivo: string | null | undefined): string | null {
  const pulito = motivo?.trim();
  if (!pulito) return null;
  return `Motivo: ${pulito}${/[.!?]$/.test(pulito) ? "" : "."}`;
}

/** Tooltip del badge «non caricato» nella palette, con il motivo se noto. */
export function tooltipNonCaricato(motivo: string | null | undefined): string {
  const base =
    "Ricerca semantica abilitata ma il modello non è caricato: risultati solo testuali (FTS5)";
  const riga = rigaMotivo(motivo);
  return riga ? `${base}. ${riga}` : base;
}

/** Data/ora del fallimento in forma leggibile; l'ISO grezzo se non parsabile. */
export function formattaQuando(iso: string): string {
  const data = new Date(iso);
  if (Number.isNaN(data.getTime())) return iso;
  return data.toLocaleString("it-IT");
}

/**
 * Dopo un'operazione fallita (es. «Inizializza») e la rilettura dello stato:
 * l'errore generico va mostrato solo se lo stato NON è `fallito`, perché in
 * quel caso il blocco dedicato ha già motivo, dettagli e «Riprova».
 */
export function mostraErroreOperazione(stato: StatoEmbeddings | null): boolean {
  return stato?.stato !== "fallito";
}

/** Esegue «Riprova». Non rifiuta mai: l'errore diventa `{ kind: "errore" }`. */
export async function eseguiRiprova(invoke: InvokeRiprova): Promise<EsitoRiprova> {
  try {
    return { kind: "ok", stato: await invoke() };
  } catch (e) {
    return { kind: "errore", messaggio: String(e).replace(/^Error: /, "") };
  }
}
