# Ricerca semantica

> Come cercare i prompt per significato e non solo per parola esatta: cosa
> cambia, come si attiva, come si bilancia, e perché tutto resta sulla tua
> macchina.

Quando il vault cresce, ritrovare un prompt diventa un problema. Ricordi
di averne scritto uno per le email formali, ma lo cerchi con "email
formale" e non salta fuori — perché quel prompt parla di "redigere una
comunicazione professionale", e non contiene nessuna delle parole che stai
digitando. La ricerca per parola esatta trova solo ciò che chiami con il
nome giusto, e a distanza di settimane il nome giusto lo hai dimenticato.

La ricerca semantica cerca **per significato**. Chiedi "scrivere email
formale" e trova anche i prompt che parlano di "redigere comunicazione
professionale", perché ne riconosce il senso pur senza una parola in
comune. È la differenza fra cercare una stringa e cercare un'idea.

Nella pratica non devi scegliere fra i due modi: la ricerca di PaP li
combina. Continua a premiare i match letterali quando cerchi un termine
tecnico preciso, e aggiunge la comprensione del significato quando cerchi
un concetto. Il risultato è una singola lista, ordinata meglio.

Tutto avviene in locale: nessun testo lascia mai la tua macchina, come
vedremo nella sezione sulla privacy.

## La prima volta

La ricerca semantica non è attiva di default, perché richiede di scaricare
un modello. Si attiva una volta sola, in **Impostazioni → Ricerca &
Embeddings** (nel gruppo delle impostazioni avanzate), con tre passi in
ordine. Ogni passo ha il suo pulsante, e il successivo si sblocca solo
quando il precedente è riuscito:

1. **Scarica il modello**: il modello di embedding (~118 MB) e il motore
   che lo esegue, con l'avanzamento in megabyte. L'app resta utilizzabile
   mentre scarica.
2. **Inizializza**: carica il modello in memoria e **attiva** la ricerca
   semantica. Resta attiva anche dopo aver chiuso l'app: a ogni avvio il
   modello si ricarica da solo, in background, senza ripremere nulla.
3. **Calcola gli embedding dei prompt**: il modello legge titolo,
   descrizione e corpo di ogni prompt e ne salva l'«impronta di
   significato». Il contatore mostra quanti prompt ci sono e quanti sono
   già analizzati (per esempio «Prompt presenti: 40 · analizzati: 32»). Il
   calcolo parte anche da solo appena il modello è caricato: il pulsante
   serve a rilanciarlo a mano. I prompt nuovi o modificati si aggiornano
   da soli al salvataggio.

Quando tutti e tre i passi hanno la spunta, in cima alla sezione compare
«Ricerca semantica attiva su tutti i prompt».

Da quel momento la ricerca per significato funziona sia nel campo **Cerca
prompt...** della lista principale sia nella Command Palette. Cerca
qualcosa con parole diverse da quelle del titolo: i prompt che devono la
loro presenza al significato hanno un piccolo badge **sem**. Se cerchi
qualcosa che non c'entra con nessun prompt, la lista resta vuota: la
ricerca semantica mostra solo i prompt abbastanza vicini per significato,
non «i meno lontani».

> **Windows**: il motore del modello (ONNX Runtime) richiede il runtime
> **Microsoft Visual C++**. L'app lo installa da sola accanto al proprio
> eseguibile, quindi non devi installare nulla. Se **Inizializza** fallisce
> lo stesso con un errore sul caricamento della libreria nativa onnxruntime,
> vedi più sotto la sezione **Quando il modello non è disponibile**.

## Come funziona

Sotto il cofano la ricerca combina due segnali indipendenti e ne fonde le
classifiche in un'unica lista, premiando i prompt che compaiono in entrambe:

| Segnale | Cosa fa | Quando vince |
|---|---|---|
| **Lessicale** | Match esatto di parole e prefissi | Termini tecnici, nomi propri, keyword specifiche |
| **Semantico** | Vicinanza di significato fra i testi | Sinonimi, parafrasi, descrizioni concettuali |

### Il modello di embedding

Di ogni prompt il modello legge **titolo, descrizione e corpo**, in
quest'ordine. Conta soprattutto l'inizio, perché il modello considera solo
il primo centinaio di parole circa: un titolo e una descrizione chiari sono il modo
migliore per farsi trovare.

Il modello usato è `paraphrase-multilingual-MiniLM-L12-v2` (~118 MB),
scelto perché lavora bene su **italiano e inglese mescolati** — e su altre
decine di lingue — il che è utile su un vault reale, dove i prompt spesso
alternano le due lingue. Si scarica al primo uso e poi resta sul disco:
da lì in avanti gira interamente sulla tua macchina.

## Bilanciare lessicale e semantico

Quanto peso dare al significato rispetto alla parola esatta lo decidi tu,
con lo slider **Hybrid alpha (lessicale ↔ semantico)** in
**Impostazioni → Ricerca & Embeddings**:

| Valore | Effetto |
|---|---|
| `0` | Solo lessicale — come la ricerca prima che la semantica esistesse |
| `0.5` (default) | Bilanciato: coglie sia le keyword sia il significato |
| `1` | Solo semantico — utile per esplorare "prompt simili" ignorando le parole |

Il valore di default (0.5) va bene per l'uso quotidiano. Alzalo verso 1 se
stai esplorando il vault a caccia di prompt affini; abbassalo verso 0 se
lavori con termini molto specifici in cui conta la parola precisa.

## Prestazioni

La ricerca resta rapida anche su vault grandi: l'embedding della query si
calcola in una trentina di millisecondi e la fusione delle classifiche è
quasi istantanea, per un totale ben sotto i 100 ms anche con decine di
migliaia di prompt. In pratica, non la sentirai.

## Memoria e scarico automatico

Il modello e il suo runtime occupano circa 150 MB di RAM. Se non usi la
ricerca semantica per un po', il client li toglie dalla memoria. La
ricerca semantica **resta attiva**: alla ricerca successiva il modello si
ricarica da solo in un paio di secondi, e la lista si aggiorna da sola
appena è pronto. Nelle Impostazioni il passo 2 lo indica come «fuori
memoria per inattività».

Quando liberare la memoria lo scegli in **Impostazioni → Ricerca &
Embeddings → Libera la memoria del modello**: dopo 5, 15 o 30 minuti di
inattività, oppure mai.

## Tag suggeriti

Lo stesso modello alimenta un secondo aiuto: mentre scrivi un prompt,
l'editor ti propone **tag pertinenti** in base al testo, sotto l'etichetta
**Suggeriti**. Funziona quando il vault ha già almeno una decina di tag con
embedding calcolato; sotto quella soglia, i suggerimenti ripiegano sui tag
che usi più spesso.

## Privacy

Nessun testo lascia mai la tua macchina. Il modello gira in locale sulla CPU
e l'embedding di ogni prompt è semplicemente un vettore di 384 numeri,
salvato accanto al prompt dentro lo stesso vault cifrato. Non ci sono
chiamate a servizi esterni durante le ricerche: attivare la ricerca
semantica non cambia in nulla le garanzie di riservatezza del vault.

## Quando il modello non è disponibile

A volte il modello non riesce a partire sul tuo computer. Succede più spesso
di quanto si pensi, perché il motore che lo esegue è una libreria nativa che
dipende dal processore e dai componenti di sistema. In questi casi l'app non
si blocca e non si chiude: la Command Palette passa alla ricerca testuale e ti
dice perché, con una riga **Motivo** sotto il messaggio «Modello di ricerca
semantica non disponibile».

Prima di caricare il modello nell'app, il client lo prova in un processo
separato, una volta sola per versione, e lo fa in background: nei primi
istanti, mentre il modello si prepara, la ricerca è solo testuale e il messaggio
dice «si sta preparando». Appena il modello è pronto la palette rifà da sola la
ricerca che hai scritto, senza che tu debba digitare altro; lo stato in
**Impostazioni** si aggiorna anche se la finestra è aperta. Se la prova fallisce, l'esito viene ricordato: la
ricerca non ritenta a ogni parola che scrivi e non rallenta. I fallimenti certi
(CPU non compatibile, errore del modello, chiusura improvvisa) restano ricordati
fino a un aggiornamento dell'app o a **Riprova**; un'attesa scaduta o un
problema momentaneo si ricordano solo finché l'app resta aperta, e al prossimo
avvio il client riprova da solo.

I motivi più comuni sono questi:

- **La CPU non supporta le istruzioni richieste** (di solito AVX). Capita sui
  processori più vecchi e in alcune macchine virtuali che non espongono tutte
  le funzioni del processore. In questo caso la ricerca semantica non è
  utilizzabile su quel computer: resta attiva la ricerca testuale.
- **Su Windows manca il runtime Visual C++.** L'app lo installa accanto al
  proprio eseguibile: se un antivirus ha rimosso quelle librerie, reinstalla
  l'app, oppure installa il *Microsoft Visual C++ Redistributable 2015-2022
  x64* dal sito Microsoft, poi premi **Riprova**. In **Dettagli** la riga
  «runtime Visual C++» dice quali librerie mancano.
- **L'app si è chiusa durante il caricamento del modello.** Il client se ne
  accorge al riavvio e non riprova da solo, per non rimanere bloccato in un
  ciclo di chiusure.
- **Il caricamento non è terminato in tempo** (90 secondi), per esempio perché
  l'antivirus sta scansionando i file del modello.
- **I file del modello risultano danneggiati.** La verifica di integrità li
  rifiuta. In questo caso compare il pulsante **Ripara** (vedi sotto).

Per vedere il motivo completo apri **Impostazioni → Ricerca & Embeddings**:
sotto lo stato compare il messaggio e, premendo **Dettagli**, le informazioni
tecniche utili se vuoi segnalare il problema. Quando pensi di aver risolto la
causa (hai installato il runtime, hai chiuso un programma che pesava sul
computer), premi **Riprova**: il client rifà la prova da capo e ti mostra il
nuovo esito. Anche un nuovo download del modello, o un aggiornamento dell'app,
cancella il vecchio esito e rifà la prova.

### Riparare i file danneggiati

Se un file del modello si rovina sul disco (un'interruzione durante il
download, un disco con errori, un antivirus che interviene), la verifica di
integrità lo rifiuta a ogni avvio e riprovare non serve: il file resta lo
stesso. Quando il client riconosce questo caso, accanto a **Riprova** compare
**Ripara**.

**Ripara** controlla uno per uno i file del modello e del suo runtime,
riscarica **solo quelli mancanti o danneggiati** (non gli ~118 MB che sono
già a posto) e poi rifà la prova di caricamento. Mostra l'avanzamento mentre
scarica e, se tutto va bene, il modello torna disponibile senza che tu debba
cancellare nulla a mano. Non puoi avviarlo mentre un altro download o un
caricamento sono in corso: aspetta qualche istante e riprova.

Anche **Scarica modello** si comporta così: i file già presenti vengono
controllati, e uno danneggiato viene riscaricato invece di essere dato per
buono.

### Download e spazio su disco

Prima di scaricare, il client controlla che nel disco che ospita i dati
dell'app ci sia abbastanza spazio libero (il necessario più un margine). Se
non basta, si ferma prima di scrivere qualsiasi cosa e ti dice quanto
spazio serve, per esempio «Spazio su disco insufficiente: servono circa 275 MB
liberi nella cartella dei dati dell'app». Libera spazio e riprova.

Se la connessione cade o il server risponde con un errore momentaneo, il
client ritenta automaticamente una volta dopo qualche secondo prima di
mostrarti un errore.

## Limiti noti

- L'embedding della query viene ricalcolato a ogni ricerca (~30 ms): non
  c'è cache per query identiche ripetute di seguito.
- La ricerca per vicinanza esamina tutti i prompt in modo lineare: su vault
  molto grandi (oltre le centinaia di migliaia di prompt) i tempi possono
  crescere.

## Disabilitare

Per tornare alla sola ricerca per parola esatta premi **Disattiva** nel
passo 2 di **Impostazioni → Ricerca & Embeddings**: il modello esce dalla
memoria e non si ricarica più all'avvio. I file del modello e gli
embedding restano sul disco, quindi per riattivarla basta **Inizializza**.
Se vuoi recuperare lo spazio devi eliminare a mano le cartelle dei
modelli nella directory dati del client.

## Vedi anche

- [`regression-testing.md`](./regression-testing.md) — la similarità `cosine` dei test golden riusa questo stesso modello di embedding.
- [`scorciatoie-tastiera.md`](./scorciatoie-tastiera.md) — come aprire velocemente la Command Palette dove la ricerca vive.
- [`troubleshooting.md`](./troubleshooting.md) — cosa fare se il download del modello o la ricerca danno problemi.
