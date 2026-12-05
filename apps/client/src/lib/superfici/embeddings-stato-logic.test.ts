/**
 * Test per embeddings-stato-logic.ts (#767).
 *
 * Copre sia il ramo positivo (Riprova che riesce, motivo presente) sia i
 * rami di fallimento (Riprova che fallisce di nuovo, comando che rifiuta,
 * motivo assente).
 */

import { describe, it, expect, vi } from "vitest";
import {
  eseguiRiprova,
  formattaQuando,
  mostraErroreOperazione,
  rigaMotivo,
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
