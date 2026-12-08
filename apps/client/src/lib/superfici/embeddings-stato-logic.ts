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
  | { stato: "in_caricamento"; model_id: string }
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
      /**
       * Il guasto è di integrità dei file in cache: «Ripara» li riscarica.
       * Backend vecchi non inviano il campo: vale `false`.
       */
      riparabile?: boolean;
    };

export type EsitoRiprova =
  | { kind: "ok"; stato: StatoEmbeddings }
  | { kind: "errore"; messaggio: string };

export type InvokeRiprova = () => Promise<StatoEmbeddings>;

/** Avanzamento del download (evento `embeddings:download:progress`). */
export interface ProgressDownload {
  file: string;
  bytes: number;
  total: number | null;
  indice_file?: number;
  totale_file?: number;
}

/**
 * Evento emesso dal backend a fine caricamento in background del modello,
 * riuscito o no (`EVENTO_CARICAMENTO_TERMINATO` in embeddings_stato.rs).
 */
export const EVENTO_CARICAMENTO_TERMINATO = "embeddings:caricamento:terminato";

/** Payload di {@link EVENTO_CARICAMENTO_TERMINATO}. */
export interface CaricamentoTerminato {
  caricato: boolean;
}

/** Stato della palette che decide se rilanciare la ricerca. */
export interface StatoRicercaPalette {
  /** L'ultima ricerca è passata da `prompt_cerca_ibrida`. */
  usaIbrida: boolean;
  /** Quella ricerca ha ripiegato sul testuale (modello non pronto). */
  modelloNonDisponibile: boolean;
  query: string;
}

/**
 * A fine caricamento la palette rilancia la ricerca solo se sta mostrando
 * il ripiego testuale di una ricerca ibrida: così passa ai risultati
 * semantici, o al motivo del guasto se il caricamento è fallito. Negli
 * altri casi i risultati a schermo restano validi e non vanno rimescolati.
 */
export function rilanciaRicercaDopoCaricamento(s: StatoRicercaPalette): boolean {
  return s.usaIbrida && s.modelloNonDisponibile && s.query.trim().length > 0;
}

/** Specchio di `ConteggioEmbeddings` in src-tauri/src/embeddings_backfill.rs. */
export interface ConteggioEmbeddings {
  /** Prompt presenti (non nel cestino). */
  totale: number;
  /** Di questi, quanti hanno già l'embedding. */
  analizzati: number;
  /** Un calcolo è in corso. */
  in_corso: boolean;
}

/** Avanzamento del calcolo, con un {@link ConteggioEmbeddings} assoluto. */
export const EVENTO_BACKFILL_PROGRESSO = "embeddings:backfill:progress";
/** Fine del calcolo; il payload ha il campo `conteggio`. */
export const EVENTO_BACKFILL_TERMINATO = "embeddings:backfill:terminato";

/** Riga del contatore, es. «Prompt presenti: 40 · analizzati: 32». */
export function testoConteggio(c: ConteggioEmbeddings): string {
  return `Prompt presenti: ${c.totale} · analizzati: ${c.analizzati}`;
}

/**
 * Stato di un passo della configurazione:
 * - `bloccato`: il passo prima non è ancora a posto, il pulsante è spento;
 * - `da_fare`: si può premere il pulsante;
 * - `in_corso`: sta lavorando (pulsante spento, avanzamento a fianco);
 * - `errore`: è fallito, servono «Riprova»/«Ripara»;
 * - `fatto`: a posto, si passa al successivo.
 */
export type StatoPasso = "bloccato" | "da_fare" | "in_corso" | "errore" | "fatto";

export interface PassiEmbeddings {
  scarica: StatoPasso;
  inizializza: StatoPasso;
  calcola: StatoPasso;
}

/** Operazione lanciata dalla pagina e non ancora conclusa. */
export type OperazioneEmbeddings =
  | ""
  | "download"
  | "init"
  | "riprova"
  | "ripara"
  | "calcola"
  | "disattiva";

/**
 * I tre passi della ricerca semantica, ognuno sbloccato solo quando il
 * precedente è `fatto`:
 * 1. **Scarica** il modello;
 * 2. **Inizializza**: carica il modello e attiva la ricerca semantica, che
 *    da quel momento si ricarica da sola a ogni avvio (`attiva`). Un modello
 *    attivo ma fuori memoria (a riposo dopo l'inattività) conta come fatto;
 * 3. **Calcola embedding** dei prompt: fatto quando tutti i prompt presenti
 *    sono analizzati.
 */
export function passiEmbeddings(
  stato: StatoEmbeddings | null,
  attiva: boolean,
  conteggio: ConteggioEmbeddings | null,
  op: OperazioneEmbeddings,
): PassiEmbeddings {
  const scaricato = stato !== null && stato.stato !== "non_scaricato";
  const scarica: StatoPasso =
    op === "download" ? "in_corso" : stato === null ? "bloccato" : scaricato ? "fatto" : "da_fare";

  let inizializza: StatoPasso;
  if (!scaricato || stato === null) inizializza = "bloccato";
  else if (op === "init" || op === "riprova" || op === "ripara") inizializza = "in_corso";
  else if (stato.stato === "fallito") inizializza = "errore";
  else if (stato.stato === "caricato") inizializza = "fatto";
  else if (stato.stato === "in_caricamento") inizializza = attiva ? "in_corso" : "da_fare";
  else inizializza = attiva ? "fatto" : "da_fare";

  let calcola: StatoPasso;
  if (inizializza !== "fatto") calcola = "bloccato";
  else if (conteggio === null) calcola = "bloccato";
  else if (op === "calcola" || conteggio.in_corso) calcola = "in_corso";
  else if (conteggio.analizzati >= conteggio.totale) calcola = "fatto";
  else calcola = "da_fare";

  return { scarica, inizializza, calcola };
}

/** La ricerca per significato è pronta: tutti e tre i passi sono fatti. */
export function ricercaSemanticaPronta(p: PassiEmbeddings): boolean {
  return p.scarica === "fatto" && p.inizializza === "fatto" && p.calcola === "fatto";
}

/** Riga di stato del passo «Inizializza». */
export function descriviInizializza(stato: StatoEmbeddings | null, attiva: boolean): string {
  if (stato === null) return "";
  switch (stato.stato) {
    case "non_scaricato":
      return "Prima scarica il modello.";
    case "caricato":
      return "Modello in memoria: la ricerca semantica è attiva e si riattiva da sola a ogni avvio.";
    case "in_caricamento":
      return "Caricamento del modello in corso…";
    case "fallito":
      return `Il modello non si carica: ${stato.motivo}`;
    case "pronto":
      return attiva
        ? "Attivo. Il modello è fuori memoria per inattività e si ricarica da solo alla prossima ricerca."
        : "Modello scaricato, non ancora inizializzato.";
  }
}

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

/**
 * «Ripara» si offre solo quando il guasto è di integrità dei file in cache
 * (campo `riparabile` dal backend); «Riprova» resta sempre disponibile.
 */
export function mostraRipara(stato: StatoEmbeddings | null): boolean {
  return stato?.stato === "fallito" && stato.riparabile === true;
}

/**
 * Esegue un'operazione che ritorna il nuovo stato («Riprova», «Ripara»).
 * Non rifiuta mai: l'errore diventa `{ kind: "errore" }`.
 */
export async function eseguiOperazioneStato(
  invoke: InvokeRiprova,
): Promise<EsitoRiprova> {
  try {
    return { kind: "ok", stato: await invoke() };
  } catch (e) {
    return { kind: "errore", messaggio: String(e).replace(/^Error: /, "") };
  }
}

/** Esegue «Riprova». Non rifiuta mai: l'errore diventa `{ kind: "errore" }`. */
export const eseguiRiprova = eseguiOperazioneStato;

/** Esegue «Ripara». Non rifiuta mai: l'errore diventa `{ kind: "errore" }`. */
export const eseguiRipara = eseguiOperazioneStato;

const BYTE_PER_MB = 1024 * 1024;

function mb(byte: number): string {
  return (byte / BYTE_PER_MB).toLocaleString("it-IT", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}

/**
 * Riga di avanzamento, es. «model.onnx (1/2): 12,3 / 118,3 MB».
 * Senza totale noto mostra solo i MB scaricati.
 */
export function formattaProgresso(p: ProgressDownload): string {
  const posizione =
    p.indice_file && p.totale_file ? ` (${p.indice_file}/${p.totale_file})` : "";
  const quantita =
    p.total && p.total > 0
      ? `${mb(p.bytes)} / ${mb(p.total)} MB`
      : `${mb(p.bytes)} MB`;
  return `${p.file}${posizione}: ${quantita}`;
}
