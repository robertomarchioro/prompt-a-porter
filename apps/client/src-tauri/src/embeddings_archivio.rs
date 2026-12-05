// Estrazione di libonnxruntime dall'archivio di release (#767: da file, non
// da un buffer in memoria).
//
// tar.gz (Linux/macOS) o zip (Windows). L'archivio è già stato verificato con
// l'hash pinnato dal chiamante: qui si legge sempre dallo STESSO descrittore
// (`File`), riavvolto a ogni passata, così i byte estratti sono quelli
// verificati anche se il percorso viene sostituito nel frattempo.

use std::fs::{self, File};
use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use crate::embeddings::apri_tmp_symlink_safe;
use crate::errore::PapErrore;

/// Estrae `path_in_archive` in `dest`.
///
/// Fix #556: estrazione atomica via file temporaneo + `rename` (stesso
/// pattern già usato da `scarica_file` per model.onnx/tokenizer.json). Senza
/// questo, un errore a metà copia (I/O, processo interrotto, disco pieno)
/// avrebbe lasciato un `dest` parzialmente scritto ma comunque presente sul
/// filesystem: la prossima `embeddings_download` lo avrebbe scambiato per
/// "già scaricato" (`lib_path.is_file()`) e non l'avrebbe MAI ri-scaricato,
/// mentre `init_session_pure` avrebbe continuato a rifiutarlo con "Verifica
/// integrità fallita" senza che l'utente avesse un modo per uscirne se non
/// cancellando il file a mano. Con l'estrazione atomica questo stato
/// inconsistente non può più prodursi: `dest` esiste solo dopo una copia
/// completa e riuscita — non serve quindi nessuna pulizia/invalidazione
/// aggiuntiva di `dir_modello` a monte.
pub(crate) fn estrai_libonnxruntime(
    archivio: &File,
    path_in_archive: &str,
    dest: &Path,
) -> Result<(), PapErrore> {
    let dest_parent = dest.parent().ok_or_else(|| {
        PapErrore::dominio(
            "Percorso di estrazione del modello di embedding non valido.",
            format!("dest senza parent: {}", dest.display()),
        )
    })?;
    fs::create_dir_all(dest_parent).map_err(|e| {
        PapErrore::dominio(
            "Impossibile preparare la cartella di estrazione di libonnxruntime.",
            format!("{e} — percorso: {}", dest_parent.display()),
        )
    })?;

    let dest_tmp = dest.with_extension("extract-partial");
    // Fix #569: rimuove un eventuale residuo — file regolare O symlink
    // pre-piazzato verso un path esterno — PRIMA di aprirlo in `create_new`
    // dentro `estrai_da_zip`/`estrai_da_tar_gz`. Copre entrambe le
    // funzioni, che ricevono sempre `dest_tmp` da qui.
    let _ = fs::remove_file(&dest_tmp);
    let risultato = if std::env::consts::OS == "windows" {
        estrai_da_zip(archivio, path_in_archive, &dest_tmp)
    } else {
        estrai_da_tar_gz(archivio, path_in_archive, &dest_tmp)
    };
    if risultato.is_err() {
        let _ = fs::remove_file(&dest_tmp);
        return risultato;
    }
    fs::rename(&dest_tmp, dest).map_err(|e| {
        PapErrore::dominio(
            crate::embeddings_download::messaggio_sostituzione(
                &e,
                "Impossibile spostare libonnxruntime estratta nella posizione finale.",
            ),
            format!("{e} — da: {} a: {}", dest_tmp.display(), dest.display()),
        )
    })?;
    Ok(())
}

fn estrai_da_zip(archivio: &File, path_in_archive: &str, dest: &Path) -> Result<(), PapErrore> {
    let mut archive = zip::ZipArchive::new(riavvolgi(archivio)?)
        .map_err(|e| PapErrore::dominio("Archivio del modello di embedding non valido.", e))?;
    let mut entry = archive
        .by_name(path_in_archive)
        .map_err(|e| PapErrore::dominio("Contenuto del modello di embedding mancante o corrotto nell'archivio.", e))?;
    // Fix #569: come `scarica_e_verifica_in_tmp`, `create_new` invece di
    // `File::create` per non seguire un eventuale symlink pre-piazzato. Il
    // residuo è già stato ripulito dal chiamante (`estrai_libonnxruntime`).
    let mut out = apri_tmp_symlink_safe(dest)?;
    std::io::copy(&mut entry, &mut out).map_err(|e| {
        PapErrore::dominio(
            "Estrazione del modello di embedding non riuscita.",
            format!("{e} — voce archivio: {path_in_archive}, destinazione: {}", dest.display()),
        )
    })?;
    Ok(())
}

/// Normalizza un path di un'entry tar rimuovendo un eventuale componente
/// `.`/`./` iniziale (`Component::CurDir`).
///
/// Fix #556 (sintomo 1): il tarball macOS di onnxruntime (verificato
/// empiricamente su `onnxruntime-osx-arm64-1.23.0.tgz`) emette tutte le
/// entry con prefisso `./` (es. `./onnxruntime-osx-arm64-1.23.0/lib/...`),
/// mentre `path_in_archive` costruito da `ort_release_filename()` non ce
/// l'ha. Il confronto per stringa esatta non trovava mai corrispondenza:
/// `estrai_libonnxruntime` falliva sempre con "file non trovato
/// nell'archivio". Su Linux/Windows il prefisso non c'è, quindi il bug non
/// era mai emerso lì.
/// ⚠️ INVARIANTE DI SICUREZZA — il risultato è SOLO una chiave di confronto
/// fra entry dell'archivio in memoria, non deve MAI diventare un percorso su
/// filesystem. Per questo qui filtriamo solo `CurDir` e lasciamo passare
/// `ParentDir` (`..`) e `RootDir` (`/`): un'entry ostile con quei componenti
/// semplicemente non combacia col target calcolato dall'app, e non c'è nulla
/// da attraversare. Se un domani questa funzione venisse riusata per costruire
/// un path di scrittura (es. un helper generico "estrai tutto l'archivio"),
/// quei due componenti diventerebbero una primitiva di path traversal: in quel
/// caso va prima cambiata in fail-closed, rifiutando `ParentDir`/`RootDir`/
/// `Prefix`. Vedi la security review della PR #566.
fn normalizza_path_archivio(p: &Path) -> PathBuf {
    p.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

/// Risolve `link_target` (relativo, letto da un'entry symlink) rispetto alla
/// directory che contiene il symlink (`symlink_dir`), gestendo `.` e `..`
/// senza toccare il filesystem: i path esistono solo dentro l'archivio in
/// memoria, non su disco.
fn risolvi_path_relativo(symlink_dir: &Path, link_target: &Path) -> PathBuf {
    let mut componenti: Vec<Component<'_>> = symlink_dir.components().collect();
    for c in link_target.components() {
        match c {
            Component::ParentDir => {
                componenti.pop();
            }
            Component::CurDir => {}
            altro => componenti.push(altro),
        }
    }
    componenti.iter().collect()
}

/// Numero massimo di hop di symlink seguiti dentro l'archivio prima di
/// arrendersi con un errore esplicito (anti-loop su un tarball
/// malformato/malevolo).
const MAX_HOP_SYMLINK: u8 = 8;

/// Segue una catena di symlink dentro un archivio tar.gz in memoria, fino a
/// trovare il path normalizzato dell'entry regolare finale.
///
/// Fix #556 (sintomo 2, bug indipendente dal prefisso `./`, riprodotto su
/// Linux): nei tarball onnxruntime linux/macOS `lib/libonnxruntime.so` (o
/// `.dylib`) è spesso un symlink verso `libonnxruntime.so.<versione>`.
/// Leggere il *contenuto* di un'entry symlink con `tar::Entry::read` non
/// segue il link: restituisce 0 byte, non i dati del target. Estrarla così
/// produce una libreria vuota che poi fallisce la verifica SHA-256 con un
/// messaggio fuorviante ("hash non corrisponde") invece del vero problema
/// ("mai seguito il symlink").
///
/// Il decoding gzip riparte dall'inizio del file dell'archivio (#767: non più
/// in memoria, ma sullo STESSO descrittore già verificato) ad ogni hop: il
/// tar crate legge solo in streaming forward, non supporta un accesso random
/// per path.
///
/// Fix #569 (difensivo, correttezza non sicurezza): gestisce anche
/// `EntryType::Link` (hard link tar), non solo `Symlink`. Senza questo
/// branch un hard link cadrebbe nel ramo "file regolare" sottostante e
/// verrebbe letto con `entry.read()` → 0 byte, riproducendo lo stesso
/// fuorviante "hash non corrisponde" già documentato sopra per i symlink
/// (fix #556). A differenza del symlink, la semantica tar vuole il
/// `link_name` di un hard link risolto rispetto alla ROOT dell'archivio,
/// non rispetto alla directory dell'entry: nessuna `risolvi_path_relativo`
/// qui, solo normalizzazione. I tarball onnxruntime reali non usano hard
/// link: questo branch non è mai stato esercitato da un archivio reale.
fn risolvi_symlink_in_archivio(
    archivio: &File,
    path_normalizzato: &Path,
) -> Result<PathBuf, PapErrore> {
    let mut corrente = path_normalizzato.to_path_buf();
    for _ in 0..MAX_HOP_SYMLINK {
        let dec = flate2::read::GzDecoder::new(BufReader::new(riavvolgi(archivio)?));
        let mut archive = tar::Archive::new(dec);
        let mut esito_entry: Option<Option<PathBuf>> = None; // None = non trovata; Some(None) = trovata, non symlink; Some(Some(target)) = trovata, symlink
        for entry in archive
            .entries()
            .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
        {
            let entry = entry.map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?;
            let entry_path = entry
                .path()
                .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
                .into_owned();
            if normalizza_path_archivio(&entry_path) != corrente {
                continue;
            }
            let entry_type = entry.header().entry_type();
            if entry_type.is_symlink() {
                let link_name = entry
                    .link_name()
                    .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
                    .ok_or_else(|| {
                        PapErrore::dominio(
                            "Estrazione del modello di embedding non riuscita.",
                            format!("tar: entry symlink {} senza link target", corrente.display()),
                        )
                    })?
                    .into_owned();
                let dir_symlink = corrente.parent().unwrap_or_else(|| Path::new(""));
                esito_entry = Some(Some(normalizza_path_archivio(&risolvi_path_relativo(
                    dir_symlink,
                    &link_name,
                ))));
            } else if entry_type.is_hard_link() {
                // Vedi doc sopra: `link_name` di un hard link è relativo
                // alla root dell'archivio, non alla dir dell'entry.
                let link_name = entry
                    .link_name()
                    .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
                    .ok_or_else(|| {
                        PapErrore::dominio(
                            "Estrazione del modello di embedding non riuscita.",
                            format!("tar: entry hard link {} senza link target", corrente.display()),
                        )
                    })?
                    .into_owned();
                esito_entry = Some(Some(normalizza_path_archivio(&link_name)));
            } else {
                esito_entry = Some(None);
            }
            break;
        }
        match esito_entry {
            None => {
                return Err(PapErrore::dominio(
                    "Contenuto del modello di embedding mancante o corrotto nell'archivio.",
                    format!("tar: file {} non trovato nell'archivio", corrente.display()),
                ))
            }
            Some(None) => return Ok(corrente),
            Some(Some(target)) => corrente = target,
        }
    }
    Err(PapErrore::dominio(
        "Estrazione del modello di embedding non riuscita.",
        format!(
            "tar: catena di symlink troppo lunga (>{MAX_HOP_SYMLINK}) risolvendo {}",
            path_normalizzato.display()
        ),
    ))
}

fn estrai_da_tar_gz(archivio: &File, path_in_archive: &str, dest: &Path) -> Result<(), PapErrore> {
    let target_normalizzato = normalizza_path_archivio(Path::new(path_in_archive));
    let target_risolto = risolvi_symlink_in_archivio(archivio, &target_normalizzato)?;

    let dec = flate2::read::GzDecoder::new(BufReader::new(riavvolgi(archivio)?));
    let mut archive = tar::Archive::new(dec);
    let mut found = false;
    for entry in archive
        .entries()
        .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
    {
        let mut entry = entry.map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?;
        let entry_path = entry
            .path()
            .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
            .into_owned();
        if normalizza_path_archivio(&entry_path) == target_risolto {
            // Fix #569: `create_new` invece di `File::create`, come in
            // `estrai_da_zip`. Il residuo è già ripulito dal chiamante.
            let mut out = apri_tmp_symlink_safe(dest)?;
            std::io::copy(&mut entry, &mut out).map_err(|e| {
                PapErrore::dominio(
                    "Estrazione del modello di embedding non riuscita.",
                    format!(
                        "{e} — voce archivio: {}, destinazione: {}",
                        target_risolto.display(),
                        dest.display()
                    ),
                )
            })?;
            found = true;
            break;
        }
    }
    if !found {
        return Err(PapErrore::dominio(
            "Contenuto del modello di embedding mancante o corrotto nell'archivio.",
            format!("tar: file {} non trovato nell'archivio", target_risolto.display()),
        ));
    }
    Ok(())
}

/// Riavvolge una copia del descrittore dell'archivio (stessa inode già
/// verificata). Le copie condividono la posizione: si usano una alla volta.
fn riavvolgi(archivio: &File) -> Result<File, PapErrore> {
    let mut copia = archivio
        .try_clone()
        .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?;
    copia
        .seek(SeekFrom::Start(0))
        .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?;
    Ok(copia)
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use crate::embeddings::{sha256_hex, verifica_sha256};
    use std::io::Write;

    /// File anonimo con i byte dati (per passare un archivio sintetico alle
    /// funzioni di estrazione, che leggono da `File`).
    pub(crate) fn in_file(bytes: &[u8]) -> File {
        let mut f = tempfile::tempfile().unwrap();
        f.write_all(bytes).unwrap();
        f
    }
    // ─────────── #556: estrazione tar.gz — prefisso `./` + entry symlink ───────────
    //
    // Diagnosi verificata empiricamente scaricando ed aprendo
    // `onnxruntime-osx-arm64-1.23.0.tgz` con questa stessa versione di `tar`
    // (0.4.46): tutte le entry hanno prefisso `./`, che il confronto per
    // stringa esatta di `path_in_archive` non gestiva (sintomo 1, la causa
    // diretta del bug macOS #556). Indipendentemente, `lib/libonnxruntime.*`
    // è spesso un symlink verso `libonnxruntime.*.<versione>`: leggerne il
    // contenuto senza risolvere il link dà 0 byte (sintomo 2, riprodotto su
    // Linux). Questo archivio sintetico riproduce ENTRAMBE le stranezze in
    // un colpo solo.

    /// Costruisce in memoria un tar.gz con:
    /// - `./onnxruntime-test/lib/libonnxruntime.so.1.23.0` — file regolare,
    ///   contenuto reale della "libreria";
    /// - `./onnxruntime-test/lib/libonnxruntime.so` — symlink relativo verso
    ///   `libonnxruntime.so.1.23.0` (stesso schema del tarball reale).
    ///
    /// Entrambe le entry hanno il prefisso `./` come nel tarball macOS reale.
    pub(crate) fn tar_gz_sintetico_con_prefisso_e_symlink(contenuto_lib: &[u8]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());

        let mut header_file = tar::Header::new_gnu();
        header_file.set_size(contenuto_lib.len() as u64);
        header_file.set_mode(0o644);
        header_file.set_cksum();
        builder
            .append_data(
                &mut header_file,
                "./onnxruntime-test/lib/libonnxruntime.so.1.23.0",
                contenuto_lib,
            )
            .unwrap();

        let mut header_link = tar::Header::new_gnu();
        header_link.set_size(0);
        header_link.set_mode(0o777);
        header_link.set_entry_type(tar::EntryType::Symlink);
        builder
            .append_link(
                &mut header_link,
                "./onnxruntime-test/lib/libonnxruntime.so",
                "libonnxruntime.so.1.23.0",
            )
            .unwrap();

        let tar_bytes = builder.into_inner().unwrap();
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&tar_bytes).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn estrai_da_tar_gz_risolve_prefisso_puntoslash_e_symlink() {
        // Regressione #556: senza i due fix (normalizzazione `./` +
        // risoluzione symlink) questo test falliva con "file non trovato
        // nell'archivio" (sintomo 1) o produceva un file da 0 byte
        // (sintomo 2, se solo la normalizzazione fosse stata applicata).
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);

        // `path_in_archive`, come costruito da `ort_release_filename`: SENZA
        // prefisso `./`, punta all'entry symlink (non al file reale).
        let path_in_archive = "onnxruntime-test/lib/libonnxruntime.so";

        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");

        estrai_da_tar_gz(&in_file(&archive), path_in_archive, &dest).unwrap();

        let estratto = std::fs::read(&dest).unwrap();
        assert_eq!(estratto, contenuto, "deve estrarre il contenuto REALE del target, non 0 byte");
    }

    #[test]
    fn estrai_da_tar_gz_file_assente_errore_esplicito() {
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("out");

        let r = estrai_da_tar_gz(&in_file(&archive), "percorso/inesistente", &dest);
        assert!(r.is_err());
        // Fix #575 (residuo): il messaggio verso l'utente è ora opaco (via
        // `PapErrore::dominio`, coerente col resto del modulo) — il dettaglio
        // grezzo "tar: file ... non trovato" finisce SOLO nel log, non più
        // nel messaggio esposto (vedi `dominio_logga_dettaglio_file_assente`
        // per la verifica del log).
        assert!(r
            .unwrap_err()
            .to_string()
            .contains("mancante o corrotto nell'archivio"));
    }

    /// Fix #575 (residuo): il ramo "file non trovato nell'archivio" di
    /// `estrai_da_tar_gz` costruiva `PapErrore::Generico` a mano — nessuna
    /// riga finiva mai nel log. Verifica che ora passi da `PapErrore::dominio`
    /// (l'unico punto che chiama `log::error!`) controllando che la riga
    /// coi dettagli grezzi arrivi davvero al logger, non solo che l'errore
    /// sia `Generico(_)` (quel match da solo non distingue un errore
    /// loggato da uno costruito a mano: `dominio()` produce anch'esso
    /// `Generico`).
    #[test]
    fn dominio_logga_dettaglio_file_assente_in_tar() {
        testing_logger::setup();
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("out");

        let r = estrai_da_tar_gz(&in_file(&archive), "percorso/davvero/inesistente", &dest);
        assert!(r.is_err());

        testing_logger::validate(|righe| {
            let trovata = righe.iter().any(|riga| {
                riga.level == log::Level::Error
                    && riga.body.contains("percorso/davvero/inesistente")
                    && riga.body.contains("non trovato")
            });
            let corpi: Vec<&str> = righe.iter().map(|r| r.body.as_str()).collect();
            assert!(
                trovata,
                "il dettaglio grezzo deve finire nel log, righe: {corpi:?}"
            );
        });
    }

    #[test]
    fn estrai_libonnxruntime_su_errore_non_lascia_dest_parziale() {
        // `estrai_libonnxruntime` (il wrapper pubblico, non `estrai_da_tar_gz`
        // direttamente) deve estrarre atomicamente: su un archivio dove il
        // path richiesto non esiste, `dest` non deve comparire sul
        // filesystem né restare in uno stato parzialmente scritto — così un
        // successivo `embeddings_download` non scambia un residuo per
        // "libonnxruntime già scaricata" (vedi doc su `estrai_libonnxruntime`).
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");

        let r = estrai_libonnxruntime(&in_file(&archive), "percorso/inesistente", &dest);
        assert!(r.is_err());
        assert!(!dest.exists(), "dest non deve esistere dopo un'estrazione fallita");
        assert!(
            fs::read_dir(dest_dir.path()).unwrap().next().is_none(),
            "nessun file temporaneo residuo nella dest dir"
        );
    }

    #[test]
    fn estrai_libonnxruntime_su_successo_scrive_dest_definitiva() {
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");

        estrai_libonnxruntime(&in_file(&archive), "onnxruntime-test/lib/libonnxruntime.so", &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto);
        // Solo il file finale, niente residui `.extract-partial`.
        let file_nella_dir: Vec<_> = fs::read_dir(dest_dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(file_nella_dir, vec![std::ffi::OsString::from("libonnxruntime.so")]);
    }

    #[test]
    fn normalizza_path_archivio_rimuove_prefisso_curdir() {
        assert_eq!(
            normalizza_path_archivio(Path::new("./a/b/c")),
            PathBuf::from("a/b/c")
        );
        // Path già senza prefisso: invariato.
        assert_eq!(
            normalizza_path_archivio(Path::new("a/b/c")),
            PathBuf::from("a/b/c")
        );
    }

    #[test]
    fn risolvi_path_relativo_link_nella_stessa_dir() {
        let risolto = risolvi_path_relativo(
            Path::new("onnxruntime-test/lib"),
            Path::new("libonnxruntime.so.1.23.0"),
        );
        assert_eq!(risolto, PathBuf::from("onnxruntime-test/lib/libonnxruntime.so.1.23.0"));
    }

    #[test]
    fn risolvi_path_relativo_gestisce_parent_dir() {
        let risolto = risolvi_path_relativo(
            Path::new("onnxruntime-test/lib"),
            Path::new("../lib64/libonnxruntime.so"),
        );
        assert_eq!(risolto, PathBuf::from("onnxruntime-test/lib64/libonnxruntime.so"));
    }

    // ─────────── #575: round-trip download → estrazione → riavvio ───────────
    //
    // Il difetto sistematico: `verifica_artefatti_cache_su_disco` e
    // `stage_lib_verificata` riusavano l'hash dell'ARCHIVIO (fix #458) per
    // verificare il file GIÀ ESTRATTO in cache, ad ogni avvio. Un archivio
    // compresso non può avere lo stesso SHA-256 del singolo file estratto al
    // suo interno: il mismatch era sistematico al 100%. Questo test
    // riproduce il ciclo completo con un fixture `.tar.gz` sintetico
    // (nessun download reale) e sarebbe fallito PRIMA del fix perché
    // `ort_release_filename()` ritornava un solo hash, riusato per entrambi
    // gli usi.

    #[test]
    fn roundtrip_hash_archivio_e_hash_file_estratto_sono_diversi_e_indipendenti() {
        // 1. "Download": archivio sintetico con lo stesso schema del
        //    tarball onnxruntime reale (prefisso `./`, entry symlink) —
        //    vedi `tar_gz_sintetico_con_prefisso_e_symlink`.
        let contenuto_lib = b"contenuto-fittizio-libonnxruntime-estratta";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto_lib);
        let sha256_archivio = sha256_hex(&archive);

        // 2. Verifica integrità dell'ARCHIVIO prima dell'estrazione (fix
        //    #458, invariata da questa PR): deve passare con l'hash
        //    dell'archivio.
        verifica_sha256(&archive, &sha256_archivio, "archivio-test", "origine-test")
            .expect("la verifica dell'archivio con il proprio hash deve passare");

        // 3. "Estrazione": stesso codice di produzione (`estrai_libonnxruntime`,
        //    che risolve il prefisso `./` e la catena di symlink, fix #556).
        let dest_dir = tempfile::tempdir().unwrap();
        let lib_path = dest_dir.path().join("libonnxruntime.so");
        estrai_libonnxruntime(&in_file(&archive), "onnxruntime-test/lib/libonnxruntime.so", &lib_path)
            .expect("l'estrazione deve riuscire");
        let bytes_estratti = std::fs::read(&lib_path).unwrap();
        assert_eq!(bytes_estratti, contenuto_lib);

        let sha256_file_estratto = sha256_hex(&bytes_estratti);

        // 4. Causa radice #575: l'hash dell'archivio (contiene overhead
        //    tar+gzip) NON PUÒ coincidere strutturalmente con l'hash del
        //    singolo file che ne è stato estratto.
        assert_ne!(
            sha256_archivio, sha256_file_estratto,
            "l'hash dell'archivio e quello del file estratto devono essere diversi per costruzione"
        );

        // 5. "Riavvio" — PRIMA del fix: `verifica_artefatti_cache_su_disco`
        //    e `stage_lib_verificata` riverificavano il file estratto con
        //    l'hash dell'ARCHIVIO. Riprodotto qui esplicitamente: deve
        //    fallire SEMPRE, a riprova del difetto sistematico segnalato
        //    nella #575.
        let esito_bug_pre_fix =
            verifica_sha256(&bytes_estratti, &sha256_archivio, "libonnxruntime", "origine-test");
        assert!(
            esito_bug_pre_fix.is_err(),
            "riproduce il bug #575: verificare il file estratto con l'hash dell'archivio deve fallire sempre"
        );

        // 6. "Riavvio" — DOPO il fix: la ri-verifica usa l'hash del file
        //    ESTRATTO (il secondo campo del ritorno di
        //    `ort_release_filename`), che è quello coerente con i byte
        //    effettivamente letti da disco ad ogni avvio.
        verifica_sha256(&bytes_estratti, &sha256_file_estratto, "libonnxruntime", "origine-test")
            .expect("con l'hash del file estratto la ri-verifica ad ogni avvio deve passare");
    }

    fn zip_sintetico(voce: &str, contenuto: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opzioni = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        w.start_file(voce, opzioni).unwrap();
        w.write_all(contenuto).unwrap();
        w.finish().unwrap().into_inner()
    }

    /// `estrai_da_zip` gira solo su Windows in produzione: senza questo
    /// roundtrip la CI Linux non coprirebbe un cambio di API della crate
    /// `zip` (major 8→9, #697) sul lookup per nome della voce.
    #[test]
    fn estrai_da_zip_estrae_la_voce_richiesta() {
        let contenuto = b"contenuto-fittizio-onnxruntime-dll";
        let voce = "onnxruntime-win-x64-1.23.0/lib/onnxruntime.dll";
        let archive = zip_sintetico(voce, contenuto);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("onnxruntime.dll.extract-partial");

        estrai_da_zip(&in_file(&archive), voce, &dest).expect("la voce presente deve essere estratta");

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto);
    }

    #[test]
    fn estrai_da_zip_voce_assente_errore_senza_creare_il_file() {
        let archive = zip_sintetico("altra/voce.dll", b"x");
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("onnxruntime.dll.extract-partial");

        let r = estrai_da_zip(
            &in_file(&archive),
            "onnxruntime-win-x64-1.23.0/lib/onnxruntime.dll",
            &dest,
        );

        assert!(r.is_err(), "una voce assente deve dare errore");
        assert!(!dest.exists(), "voce assente: nessun file creato");
    }

    #[test]
    fn estrai_libonnxruntime_residuo_regolare_non_blocca_estrazione_successiva() {
        // Fix #569: un `.extract-partial` residuo — lasciato da un
        // tentativo precedente interrotto a metà (crash, I/O fallito) —
        // NON deve bloccare per sempre il prossimo tentativo con
        // `AlreadyExists`, dato che ora si usa `create_new`.
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");
        let dest_tmp = dest.with_extension("extract-partial");
        std::fs::write(&dest_tmp, b"residuo-di-un-tentativo-precedente").unwrap();

        estrai_libonnxruntime(&in_file(&archive), "onnxruntime-test/lib/libonnxruntime.so", &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto);
    }

    #[test]
    fn estrai_libonnxruntime_errore_con_residuo_regolare_pulisce_dest_tmp() {
        // Un residuo pre-esistente non deve nemmeno sopravvivere a
        // un'estrazione fallita: il ramo d'errore ripulisce `dest_tmp`
        // esattamente come nel caso senza residuo.
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");
        let dest_tmp = dest.with_extension("extract-partial");
        std::fs::write(&dest_tmp, b"residuo").unwrap();

        let r = estrai_libonnxruntime(&in_file(&archive), "percorso/inesistente", &dest);
        assert!(r.is_err());
        assert!(!dest.exists());
        assert!(
            fs::read_dir(dest_dir.path()).unwrap().next().is_none(),
            "il residuo pre-esistente deve essere ripulito, non lasciato sul filesystem"
        );
    }

    #[cfg(unix)]
    #[test]
    fn estrai_libonnxruntime_residuo_symlink_non_scrive_attraverso_il_link() {
        // Fix #569 (il caso di sicurezza vero e proprio): un
        // `.extract-partial` PRE-PIAZZATO come symlink verso un path
        // ESTERNO alla dest dir (attacker-controlled) non deve essere
        // seguito da `create_new` — il contenuto estratto deve finire
        // SOLO in `dest`, MAI scritto attraverso il link nel bersaglio.
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");
        let dest_tmp = dest.with_extension("extract-partial");

        let fuori_dir = tempfile::tempdir().unwrap();
        let bersaglio_esterno = fuori_dir.path().join("scrittura-non-autorizzata");
        std::os::unix::fs::symlink(&bersaglio_esterno, &dest_tmp).unwrap();

        estrai_libonnxruntime(&in_file(&archive), "onnxruntime-test/lib/libonnxruntime.so", &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto, "il contenuto deve arrivare in dest");
        assert!(
            !bersaglio_esterno.exists(),
            "il bersaglio del symlink pre-piazzato non deve mai essere scritto"
        );
    }
}
