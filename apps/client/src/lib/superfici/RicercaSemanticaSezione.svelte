<script lang="ts">
  /**
   * Impostazioni → Ricerca & Embeddings.
   *
   * Tre passi in fila, ognuno con il suo pulsante; il successivo si sblocca
   * solo quando il precedente è a posto (logica in `passiEmbeddings`):
   *   1. Scarica il modello
   *   2. Inizializza (attiva la ricerca semantica, che resta attiva ai riavvii)
   *   3. Calcola gli embedding dei prompt, con il contatore presenti/analizzati
   *
   * Il backend calcola gli embedding anche da solo appena il modello è
   * caricato: questa pagina ne mostra l'avanzamento con gli eventi
   * `embeddings:backfill:*` e il pulsante serve a lanciarlo a mano.
   */
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onMount, onDestroy } from "svelte";
  import { Check, Loader, Lock, TriangleAlert } from "lucide-svelte";
  import {
    EVENTO_BACKFILL_PROGRESSO,
    EVENTO_BACKFILL_TERMINATO,
    EVENTO_CARICAMENTO_TERMINATO,
    descriviInizializza,
    eseguiRipara,
    eseguiRiprova,
    formattaProgresso,
    formattaQuando,
    mostraRipara,
    passiEmbeddings,
    ricercaSemanticaPronta,
    testoConteggio,
    type ConteggioEmbeddings,
    type OperazioneEmbeddings,
    type ProgressDownload,
    type StatoEmbeddings,
    type StatoPasso,
  } from "./embeddings-stato-logic";

  interface Props {
    /** Peso semantico della ricerca ibrida (salvato dalla modale). */
    alpha: number;
    onAlpha: (valore: number) => void;
    /** Secondi di inattività dopo cui il modello esce dalla memoria (0 = mai). */
    idleSecondi: number;
    onIdle: (secondi: number) => void;
  }

  let { alpha, onAlpha, idleSecondi, onIdle }: Props = $props();

  const SCELTE_IDLE: { secondi: number; etichetta: string }[] = [
    { secondi: 0, etichetta: "Mai: resta in memoria" },
    { secondi: 300, etichetta: "Dopo 5 minuti" },
    { secondi: 900, etichetta: "Dopo 15 minuti" },
    { secondi: 1800, etichetta: "Dopo 30 minuti" },
  ];

  let stato = $state<StatoEmbeddings | null>(null);
  let attiva = $state(false);
  let conteggio = $state<ConteggioEmbeddings | null>(null);
  let op = $state<OperazioneEmbeddings>("");
  let errore = $state("");
  let progressoDownload = $state<ProgressDownload | null>(null);

  let passi = $derived(passiEmbeddings(stato, attiva, conteggio, op));
  let pronta = $derived(ricercaSemanticaPronta(passi));

  const ascolti: UnlistenFn[] = [];
  let distrutto = false;

  function messaggio(e: unknown): string {
    return String(e).replace(/^Error: /, "");
  }

  async function leggiTutto(): Promise<void> {
    try {
      const [s, p] = await Promise.all([
        invoke<StatoEmbeddings>("embeddings_status"),
        invoke<{ ricerca_semantica_abilitata: boolean }>("preferenze_carica"),
      ]);
      stato = s;
      attiva = p.ricerca_semantica_abilitata;
    } catch (e) {
      errore = messaggio(e);
    }
    await leggiConteggio();
  }

  async function leggiConteggio(): Promise<void> {
    try {
      conteggio = await invoke<ConteggioEmbeddings>("embeddings_conteggio");
    } catch (e) {
      // Vault chiuso: il contatore resta vuoto, il passo 3 resta spento.
      console.error("[ricerca semantica] conteggio", e);
      conteggio = null;
    }
  }

  async function esegui(
    nome: OperazioneEmbeddings,
    azione: () => Promise<void>,
  ): Promise<void> {
    errore = "";
    op = nome;
    try {
      await azione();
    } catch (e) {
      errore = messaggio(e);
    } finally {
      op = "";
      progressoDownload = null;
      await leggiTutto();
    }
  }

  const scarica = () => esegui("download", () => invoke("embeddings_download"));

  const inizializza = () => esegui("init", () => invoke("embeddings_init"));

  const riprova = () =>
    esegui("riprova", async () => {
      const esito = await eseguiRiprova(() => invoke<StatoEmbeddings>("embeddings_riprova"));
      if (esito.kind === "errore") throw new Error(esito.messaggio);
    });

  const ripara = () =>
    esegui("ripara", async () => {
      const esito = await eseguiRipara(() => invoke<StatoEmbeddings>("embeddings_ripara"));
      if (esito.kind === "errore") throw new Error(esito.messaggio);
    });

  const calcola = () =>
    esegui("calcola", async () => {
      conteggio = await invoke<ConteggioEmbeddings>("embeddings_calcola");
    });

  const disattiva = () => esegui("disattiva", () => invoke("embeddings_disattiva"));

  onMount(() => {
    void leggiTutto();
    void (async () => {
      const registrati = await Promise.all([
        listen<ProgressDownload>("embeddings:download:progress", (e) => {
          progressoDownload = e.payload;
        }),
        listen(EVENTO_CARICAMENTO_TERMINATO, () => {
          if (op === "") void leggiTutto();
        }),
        listen<ConteggioEmbeddings>(EVENTO_BACKFILL_PROGRESSO, (e) => {
          conteggio = e.payload;
        }),
        listen<{ conteggio: ConteggioEmbeddings }>(EVENTO_BACKFILL_TERMINATO, (e) => {
          conteggio = e.payload.conteggio;
        }),
      ]);
      // Registrazione asincrona: se la sezione è già chiusa, niente orfani.
      if (distrutto) registrati.forEach((u) => u());
      else ascolti.push(...registrati);
    })();
  });

  onDestroy(() => {
    distrutto = true;
    ascolti.forEach((u) => u());
  });

  const ETICHETTA: Record<StatoPasso, string> = {
    bloccato: "In attesa del passo precedente",
    da_fare: "Da fare",
    in_corso: "In corso",
    errore: "Non riuscito",
    fatto: "Fatto",
  };
</script>

{#snippet icona(s: StatoPasso)}
  <span class="icona {s}" aria-label={ETICHETTA[s]} title={ETICHETTA[s]}>
    {#if s === "fatto"}<Check size={14} />
    {:else if s === "in_corso"}<Loader size={14} class="gira" />
    {:else if s === "errore"}<TriangleAlert size={14} />
    {:else if s === "bloccato"}<Lock size={14} />
    {/if}
  </span>
{/snippet}

<h3>Ricerca &amp; Embeddings</h3>
<p class="hint">
  La ricerca semantica trova i prompt per significato, non solo per parola
  esatta: nella lista principale e nella palette. Funziona in locale, nessun
  testo lascia il computer. Segui i tre passi in ordine.
</p>

<p class="riepilogo" class:ok={pronta}>
  {#if pronta}
    Ricerca semantica attiva su tutti i prompt.
  {:else}
    Ricerca semantica non ancora pronta: la ricerca usa solo il testo esatto.
  {/if}
</p>

{#if errore}
  <p class="msg-err">{errore}</p>
{/if}

<ol class="passi">
  <li class="passo {passi.scarica}">
    <div class="testa">
      {@render icona(passi.scarica)}
      <span class="titolo">1. Scarica il modello</span>
    </div>
    <p class="hint">
      Modello multilingue (~118 MB) e il motore che lo esegue. Si scarica una
      volta sola.
    </p>
    {#if stato?.stato === "non_scaricato"}
      <p class="hint">Cartella: <code>{stato.path_atteso}</code></p>
    {/if}
    <button
      type="button"
      class="btn-primary"
      onclick={scarica}
      disabled={passi.scarica !== "da_fare" || op !== ""}
    >
      {passi.scarica === "in_corso" ? "Scarico…" : passi.scarica === "fatto" ? "Scaricato" : "Scarica modello"}
    </button>
    {#if progressoDownload && (op === "download" || op === "ripara")}
      <p class="hint">{formattaProgresso(progressoDownload)}</p>
    {/if}
  </li>

  <li class="passo {passi.inizializza}">
    <div class="testa">
      {@render icona(passi.inizializza)}
      <span class="titolo">2. Inizializza</span>
    </div>
    <p class="hint">
      Carica il modello e attiva la ricerca semantica. Resta attiva ai
      riavvii: all'avvio il modello si ricarica da solo.
    </p>
    {#if stato && stato.stato !== "non_scaricato"}
      <p class="hint stato">{descriviInizializza(stato, attiva)}</p>
    {/if}
    {#if stato?.stato === "fallito"}
      <p class="hint">
        Ultimo tentativo: {formattaQuando(stato.quando)}. Non riprovo da solo.
        {#if mostraRipara(stato)}
          Un file del modello risulta danneggiato: «Ripara» riscarica solo
          quello.
        {/if}
      </p>
      {#if stato.dettaglio}
        <details>
          <summary>Dettagli</summary>
          <pre class="dettaglio">{stato.dettaglio}</pre>
        </details>
      {/if}
      <div class="riga-azioni">
        <button type="button" class="btn-primary" onclick={riprova} disabled={op !== ""}>
          {op === "riprova" ? "Riprovo…" : "Riprova"}
        </button>
        {#if mostraRipara(stato)}
          <button type="button" class="btn-primary" onclick={ripara} disabled={op !== ""}>
            {op === "ripara" ? "Riparo…" : "Ripara"}
          </button>
        {/if}
      </div>
    {:else}
      <div class="riga-azioni">
        <button
          type="button"
          class="btn-primary"
          onclick={inizializza}
          disabled={passi.inizializza !== "da_fare" || op !== ""}
        >
          {passi.inizializza === "in_corso" ? "Inizializzo…" : passi.inizializza === "fatto" ? "Inizializzato" : "Inizializza"}
        </button>
        {#if attiva}
          <button type="button" class="btn-ghost" onclick={disattiva} disabled={op !== ""}>
            {op === "disattiva" ? "Disattivo…" : "Disattiva"}
          </button>
        {/if}
      </div>
    {/if}
  </li>

  <li class="passo {passi.calcola}">
    <div class="testa">
      {@render icona(passi.calcola)}
      <span class="titolo">3. Calcola gli embedding dei prompt</span>
    </div>
    <p class="hint">
      Il modello legge titolo, descrizione e corpo di ogni prompt. Parte anche
      da solo appena il modello è caricato; i prompt nuovi o modificati si
      aggiornano al salvataggio.
    </p>
    {#if conteggio}
      <p class="contatore" aria-live="polite">
        {testoConteggio(conteggio)}
      </p>
      {#if conteggio.totale > 0}
        <progress max={conteggio.totale} value={conteggio.analizzati}></progress>
      {/if}
    {:else if passi.inizializza === "fatto"}
      <p class="hint">Apri il vault per vedere il conteggio.</p>
    {/if}
    <button
      type="button"
      class="btn-primary"
      onclick={calcola}
      disabled={passi.calcola !== "da_fare" || op !== ""}
    >
      {passi.calcola === "in_corso" ? "Calcolo…" : passi.calcola === "fatto" ? "Tutti analizzati" : "Calcola embedding"}
    </button>
  </li>
</ol>

<div class="campo">
  <span class="campo-label">
    Peso del significato nella ricerca
    <strong class="num">{alpha.toFixed(2)}</strong>
  </span>
  <input
    type="range"
    min="0"
    max="1"
    step="0.05"
    value={alpha}
    disabled={!pronta}
    onchange={(e) => onAlpha(parseFloat((e.currentTarget as HTMLInputElement).value))}
  />
  <p class="hint">
    0 = solo parole esatte · 1 = solo significato · 0,5 bilanciato.
  </p>
</div>

<div class="campo">
  <label class="campo-label" for="idle-unload">Libera la memoria del modello</label>
  <select
    id="idle-unload"
    value={idleSecondi}
    onchange={(e) => onIdle(parseInt((e.currentTarget as HTMLSelectElement).value, 10))}
  >
    {#each SCELTE_IDLE as scelta (scelta.secondi)}
      <option value={scelta.secondi}>{scelta.etichetta}</option>
    {/each}
    {#if !SCELTE_IDLE.some((c) => c.secondi === idleSecondi)}
      <option value={idleSecondi}>Dopo {Math.round(idleSecondi / 60)} minuti</option>
    {/if}
  </select>
  <p class="hint">
    Il modello occupa circa 150 MB di RAM. Se esce dalla memoria per
    inattività resta attivo: si ricarica da solo alla ricerca successiva, in
    un paio di secondi.
  </p>
</div>

<style>
  h3 {
    margin: 0 0 var(--sp-1) 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-semibold);
    color: var(--text-strong);
  }

  .hint {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .hint.stato {
    color: var(--text-default);
  }

  .riepilogo {
    margin: var(--sp-2) 0;
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    font-size: var(--fs-sm);
    color: var(--text-default);
  }

  .riepilogo.ok {
    border-color: var(--accent-success, #6cb86c);
    color: var(--accent-success, #6cb86c);
  }

  .msg-err {
    margin: 0 0 var(--sp-2) 0;
    color: var(--accent-danger, #d9534f);
    font-size: var(--fs-xs);
  }

  .passi {
    list-style: none;
    margin: 0 0 var(--sp-3) 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }

  .passo {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: var(--sp-2) var(--sp-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
  }

  .passo.bloccato {
    opacity: 0.55;
  }

  .passo.errore {
    border-color: var(--accent-danger, #d9534f);
  }

  .passo.fatto {
    border-color: var(--accent-success, #6cb86c);
  }

  .testa {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }

  .titolo {
    font-size: var(--fs-sm);
    font-weight: var(--fw-semibold);
    color: var(--text-strong);
  }

  .icona {
    display: inline-flex;
    width: 18px;
    justify-content: center;
    color: var(--text-muted);
  }

  .icona.fatto {
    color: var(--accent-success, #6cb86c);
  }

  .icona.errore {
    color: var(--accent-danger, #d9534f);
  }

  .icona :global(.gira) {
    animation: gira 1s linear infinite;
  }

  @keyframes gira {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .icona :global(.gira) {
      animation: none;
    }
  }

  .contatore {
    margin: 0;
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
    color: var(--text-strong);
  }

  progress {
    width: 100%;
    max-width: 320px;
    accent-color: var(--accent-team);
  }

  .riga-azioni {
    display: flex;
    gap: 6px;
  }

  .btn-ghost,
  .btn-primary {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 6px var(--sp-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
    cursor: pointer;
    align-self: flex-start;
  }

  .btn-primary {
    background: var(--accent-team);
    color: var(--accent-team-on);
    border-color: transparent;
  }

  .btn-ghost {
    background: var(--bg-input);
    color: var(--text-default);
  }

  .btn-primary:disabled,
  .btn-ghost:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .dettaglio {
    margin: 0.4rem 0;
    padding: 0.5rem;
    max-height: 12rem;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font-size: var(--fs-xs);
    user-select: text;
  }

  .campo {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .campo-label {
    font-size: var(--fs-sm);
    color: var(--text-default);
    font-weight: var(--fw-medium);
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }

  .num {
    font-variant-numeric: tabular-nums;
    color: var(--text-strong);
  }

  input[type="range"] {
    accent-color: var(--accent-team);
    max-width: 320px;
  }

  .campo + .campo {
    margin-top: var(--sp-3);
  }

  select {
    align-self: flex-start;
    padding: 4px var(--sp-2);
    background: var(--bg-input);
    color: var(--text-default);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
  }
</style>
