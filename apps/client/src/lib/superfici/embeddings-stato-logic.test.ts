/**
 * Test per embeddings-stato-logic.ts (#767).
 *
 * Copre sia il ramo positivo (Riprova che riesce, motivo presente) sia i
 * rami di fallimento (Riprova che fallisce di nuovo, comando che rifiuta,
 * motivo assente).
 */

import { describe, it, expect, vi } from "vitest";
import {
  descriviInizializza,
  passiEmbeddings,
  ricercaSemanticaPronta,
  testoConteggio,
  type ConteggioEmbeddings,
  eseguiRipara,
  eseguiRiprova,
  formattaProgresso,
  formattaQuando,
  mostraErroreOperazione,
  mostraRipara,
  rigaMotivo,
  rilanciaRicercaDopoCaricamento,
  titoloNonDisponibile,
  tooltipNonCaricato,
  type StatoEmbeddings,
} from "./embeddings-stato-logic";

const caricato: StatoEmbeddings = {
  stato: "caricato",
  model_id: "multilingual-MiniLM-L12-v2",
  dimensione: 384,
};

const fallito: StatoEmbeddings = {
  stato: "fallito",
  model_id: "multilingual-MiniLM-L12-v2",
  motivo: "La CPU non supporta le istruzioni richieste dal modello (ad esempio AVX).",
  dettaglio: "Il processo di verifica è terminato con segnale 4.",
  quando: "2026-12-05T10:00:00Z",
};

describe("eseguiRiprova", () => {
  it("ritorna lo stato caricato quando il tentativo riesce", async () => {
    const invoke = vi.fn().mockResolvedValue(caricato);

    const esito = await eseguiRiprova(invoke);

    expect(esito).toEqual({ kind: "ok", stato: caricato });
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("ritorna lo stato fallito (non un errore) se il tentativo fallisce di nuovo", async () => {
    const esito = await eseguiRiprova(() => Promise.resolve(fallito));

    expect(esito.kind).toBe("ok");
    if (esito.kind === "ok" && esito.stato.stato === "fallito") {
      expect(esito.stato.motivo).toContain("AVX");
      expect(esito.stato.dettaglio).toContain("segnale 4");
    } else {
      throw new Error("atteso stato fallito");
    }
  });

  it("trasforma un rifiuto del comando in un errore leggibile, senza rifiutare", async () => {
    const esito = await eseguiRiprova(() =>
      Promise.reject(new Error("Modello non scaricato: scaricalo da Impostazioni.")),
    );

    expect(esito).toEqual({
      kind: "errore",
      messaggio: "Modello non scaricato: scaricalo da Impostazioni.",
    });
  });

  it("gestisce un rifiuto con una stringa (come fa Tauri)", async () => {
    const esito = await eseguiRiprova(() => Promise.reject("Il modello è già in caricamento"));

    expect(esito).toEqual({ kind: "errore", messaggio: "Il modello è già in caricamento" });
  });
});

describe("rigaMotivo e tooltip", () => {
  it("compone la riga col motivo e aggiunge il punto se manca", () => {
    expect(rigaMotivo("La CPU non è supportata")).toBe("Motivo: La CPU non è supportata.");
    expect(rigaMotivo("Timeout scaduto.")).toBe("Motivo: Timeout scaduto.");
  });

  it("non produce nulla senza motivo", () => {
    expect(rigaMotivo(null)).toBeNull();
    expect(rigaMotivo(undefined)).toBeNull();
    expect(rigaMotivo("   ")).toBeNull();
  });

  it("il tooltip include il motivo quando c'è, altrimenti resta generico", () => {
    expect(tooltipNonCaricato("CPU non supportata")).toContain("Motivo: CPU non supportata.");
    expect(tooltipNonCaricato(null)).not.toContain("Motivo");
    expect(tooltipNonCaricato(null)).toContain("solo testuali");
  });

  it("il titolo resta quello storico della palette", () => {
    expect(titoloNonDisponibile()).toBe("Modello di ricerca semantica non disponibile");
  });
});

describe("mostraErroreOperazione", () => {
  it("nasconde l'errore generico se lo stato riletto è fallito", () => {
    expect(mostraErroreOperazione(fallito)).toBe(false);
  });

  it("mostra l'errore negli altri casi, anche con stato non ancora noto", () => {
    expect(mostraErroreOperazione(caricato)).toBe(true);
    expect(mostraErroreOperazione(null)).toBe(true);
    expect(
      mostraErroreOperazione({
        stato: "pronto",
        model_id: "m",
        path: "/p",
        size_mb: 118,
      }),
    ).toBe(true);
  });
});

describe("mostraRipara", () => {
  it("mostra «Ripara» solo per un fallimento marcato riparabile", () => {
    expect(mostraRipara({ ...fallito, riparabile: true })).toBe(true);
  });

  it("non lo mostra per un fallimento non riparabile o da backend vecchio", () => {
    expect(mostraRipara({ ...fallito, riparabile: false })).toBe(false);
    expect(mostraRipara(fallito)).toBe(false);
  });

  it("non lo mostra negli altri stati né senza stato", () => {
    expect(mostraRipara(caricato)).toBe(false);
    expect(mostraRipara(null)).toBe(false);
  });
});

describe("eseguiRipara", () => {
  it("ritorna il nuovo stato quando la riparazione riesce", async () => {
    const invoke = vi.fn().mockResolvedValue(caricato);

    const esito = await eseguiRipara(invoke);

    expect(esito).toEqual({ kind: "ok", stato: caricato });
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("ritorna lo stato fallito (non un errore) se il caricamento fallisce ancora", async () => {
    const invoke = vi.fn().mockResolvedValue(fallito);

    expect(await eseguiRipara(invoke)).toEqual({ kind: "ok", stato: fallito });
  });

  it("trasforma un rifiuto (spazio insufficiente, comando occupato) in un errore leggibile", async () => {
    const invoke = vi
      .fn()
      .mockRejectedValue(
        "Spazio su disco insufficiente: servono circa 300 MB liberi nella cartella dei dati dell'app.",
      );

    const esito = await eseguiRipara(invoke);

    expect(esito).toEqual({
      kind: "errore",
      messaggio:
        "Spazio su disco insufficiente: servono circa 300 MB liberi nella cartella dei dati dell'app.",
    });
  });

  it("toglie il prefisso «Error: » dei rifiuti con Error", async () => {
    const invoke = vi.fn().mockRejectedValue(new Error("Caricamento in corso"));

    expect(await eseguiRipara(invoke)).toEqual({
      kind: "errore",
      messaggio: "Caricamento in corso",
    });
  });
});

describe("formattaProgresso", () => {
  it("mostra file, posizione e MB su totale", () => {
    const testo = formattaProgresso({
      file: "model.onnx",
      bytes: 12.3 * 1024 * 1024,
      total: 118.3 * 1024 * 1024,
      indice_file: 1,
      totale_file: 2,
    });

    expect(testo).toContain("model.onnx (1/2)");
    expect(testo).toMatch(/12,3 \/ 118,3 MB$/);
  });

  it("senza totale noto mostra solo i MB scaricati, senza posizione se manca", () => {
    const testo = formattaProgresso({
      file: "tokenizer.json",
      bytes: 2 * 1024 * 1024,
      total: null,
    });

    expect(testo).toBe("tokenizer.json: 2,0 MB");
  });
});

describe("formattaQuando", () => {
  it("formatta una data ISO valida", () => {
    const testo = formattaQuando("2026-12-05T10:00:00Z");
    expect(testo).toContain("2026");
    expect(testo).not.toBe("2026-12-05T10:00:00Z");
  });

  it("restituisce il testo grezzo se non è una data", () => {
    expect(formattaQuando("non-una-data")).toBe("non-una-data");
  });
});

describe("rilanciaRicercaDopoCaricamento", () => {
  const inPreparazione = {
    usaIbrida: true,
    modelloNonDisponibile: true,
    query: "riassunto",
  };

  it("rilancia la ricerca ibrida ripiegata sul testuale", () => {
    expect(rilanciaRicercaDopoCaricamento(inPreparazione)).toBe(true);
  });

  it("non rilancia se la ricerca ibrida aveva già il modello", () => {
    expect(
      rilanciaRicercaDopoCaricamento({
        ...inPreparazione,
        modelloNonDisponibile: false,
      }),
    ).toBe(false);
  });

  it("non rilancia una ricerca solo testuale (semantica spenta o query vuota)", () => {
    expect(
      rilanciaRicercaDopoCaricamento({ ...inPreparazione, usaIbrida: false }),
    ).toBe(false);
  });

  it("non rilancia con la query vuota o di soli spazi", () => {
    expect(
      rilanciaRicercaDopoCaricamento({ ...inPreparazione, query: "   " }),
    ).toBe(false);
  });
});

describe("passiEmbeddings", () => {
  const nonScaricato: StatoEmbeddings = { stato: "non_scaricato", model_id: "m", path_atteso: "/x" };
  const pronto: StatoEmbeddings = { stato: "pronto", model_id: "m", path: "/x", size_mb: 118 };
  const caricato: StatoEmbeddings = { stato: "caricato", model_id: "m", dimensione: 384 };
  const inCaricamento: StatoEmbeddings = { stato: "in_caricamento", model_id: "m" };
  const fallito: StatoEmbeddings = {
    stato: "fallito",
    model_id: "m",
    motivo: "CPU",
    dettaglio: null,
    quando: "2026-12-08T10:00:00Z",
  };
  const conteggio = (analizzati: number, totale = 40, in_corso = false): ConteggioEmbeddings => ({
    totale,
    analizzati,
    in_corso,
  });

  it("senza modello si può solo scaricare, gli altri passi sono spenti", () => {
    expect(passiEmbeddings(nonScaricato, false, conteggio(0), "")).toEqual({
      scarica: "da_fare",
      inizializza: "bloccato",
      calcola: "bloccato",
    });
  });

  it("durante il download tutto il resto aspetta", () => {
    const p = passiEmbeddings(nonScaricato, false, conteggio(0), "download");
    expect(p.scarica).toBe("in_corso");
    expect(p.inizializza).toBe("bloccato");
  });

  it("scaricato ma non inizializzato: si sblocca solo Inizializza", () => {
    expect(passiEmbeddings(pronto, false, conteggio(0), "")).toEqual({
      scarica: "fatto",
      inizializza: "da_fare",
      calcola: "bloccato",
    });
  });

  it("inizializzato con prompt da analizzare: si sblocca Calcola", () => {
    expect(passiEmbeddings(caricato, true, conteggio(12), "").calcola).toBe("da_fare");
  });

  it("tutti i prompt analizzati: ricerca pronta", () => {
    const p = passiEmbeddings(caricato, true, conteggio(40), "");
    expect(p.calcola).toBe("fatto");
    expect(ricercaSemanticaPronta(p)).toBe(true);
  });

  it("un modello attivo ma fuori memoria per inattività resta inizializzato", () => {
    const p = passiEmbeddings(pronto, true, conteggio(40), "");
    expect(p.inizializza).toBe("fatto");
    expect(ricercaSemanticaPronta(p)).toBe(true);
  });

  it("all'avvio, con il modello in caricamento, Inizializza è in corso e Calcola aspetta", () => {
    const p = passiEmbeddings(inCaricamento, true, conteggio(0), "");
    expect(p.inizializza).toBe("in_corso");
    expect(p.calcola).toBe("bloccato");
  });

  it("caricamento fallito: Inizializza in errore e Calcola spento", () => {
    const p = passiEmbeddings(fallito, true, conteggio(0), "");
    expect(p.inizializza).toBe("errore");
    expect(p.calcola).toBe("bloccato");
    expect(ricercaSemanticaPronta(p)).toBe(false);
  });

  it("calcolo in corso dal backend o dal pulsante", () => {
    expect(passiEmbeddings(caricato, true, conteggio(5, 40, true), "").calcola).toBe("in_corso");
    expect(passiEmbeddings(caricato, true, conteggio(5), "calcola").calcola).toBe("in_corso");
  });

  it("vault vuoto: niente da calcolare, il passo è fatto", () => {
    expect(passiEmbeddings(caricato, true, conteggio(0, 0), "").calcola).toBe("fatto");
  });

  it("stato non ancora letto: nessun passo cliccabile", () => {
    expect(passiEmbeddings(null, false, null, "")).toEqual({
      scarica: "bloccato",
      inizializza: "bloccato",
      calcola: "bloccato",
    });
  });
});

describe("testoConteggio e descriviInizializza", () => {
  it("mostra presenti e analizzati", () => {
    expect(testoConteggio({ totale: 40, analizzati: 32, in_corso: true })).toBe(
      "Prompt presenti: 40 · analizzati: 32",
    );
  });

  it("distingue modello a riposo da modello mai inizializzato", () => {
    const pronto: StatoEmbeddings = { stato: "pronto", model_id: "m", path: "/x", size_mb: 1 };
    expect(descriviInizializza(pronto, true)).toMatch(/si ricarica da solo/);
    expect(descriviInizializza(pronto, false)).toMatch(/non ancora inizializzato/);
  });
});
