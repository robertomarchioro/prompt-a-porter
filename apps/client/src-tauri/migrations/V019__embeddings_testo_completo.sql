-- V019: azzera gli embedding dei prompt.
--
-- Fino a V018 l'embedding di un prompt veniva calcolato sul solo corpo
-- (troncato a 128 token): titolo e descrizione, che dicono di cosa parla il
-- prompt, restavano fuori. Ora il testo è «titolo + descrizione + corpo».
-- Gli embedding vecchi non sono confrontabili con quelli nuovi: si
-- cancellano e il backfill automatico, che parte quando il modello è
-- caricato, li ricalcola. Gli embedding dei tag (TagsEmbeddings) non
-- cambiano.

DELETE FROM PromptsEmbeddings;
