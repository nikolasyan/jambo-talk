//! A atualização: procura a versão nova, baixa, confere a assinatura e chama o instalador.
//!
//! O aviso (`latest.json`), a assinatura e os argumentos do instalador são os da v0.1.3: ela
//! atualiza pra versão nova, e a nova pras próximas, pelo mesmo caminho.

use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use minisign_verify::{PublicKey, Signature};
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use windows::{
    core::{w, PCWSTR},
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use crate::wide;

/// Quanto esperar a conexão, e quanto um download pode ficar sem andar.
const CONNECT: Duration = Duration::from_secs(15);
const STALL: Duration = Duration::from_secs(60);

/// O aviso tem uns 2 KB, e o instalador, uns megas. Mais que isto não é nosso.
const MAX_NOTICE: usize = 256 * 1024;
const MAX_INSTALLER: usize = 300 * 1024 * 1024;

/// O começo do nome da pasta de cada instalador baixado, dentro da temporária do Windows. As
/// versões desde a 0.2.0 usam o mesmo: é por ele que o [`sweep`] acha as sobras.
const FOLDER: &str = "jambo-talk-";

/// Um instalador mais novo que isto ainda pode estar em uso.
const STILL_FRESH: Duration = Duration::from_secs(60 * 60);

/// Passar por cima sem perguntas, avisar que é atualização e abrir o app de novo no fim.
const ARGS: &str = "/P /UPDATE /R /ARGS";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error("não deu pra falar com o GitHub: {0}")]
    Network(String),
    #[error("o aviso de versão nova veio estragado: {0}")]
    BadNotice(String),
    #[error("o instalador que chegou não tem a assinatura do Jambo Talk")]
    BadSignature,
    #[error("não deu pra guardar o instalador: {0}")]
    Disk(String),
    #[error("o Windows não abriu o instalador (código {0})")]
    Launch(isize),
}

impl From<reqwest::Error> for UpdateError {
    fn from(err: reqwest::Error) -> Self {
        // O motivo de verdade fica embrulhado lá dentro. O endereço não interessa.
        let err = err.without_url();
        let mut text = err.to_string();
        let mut inner = std::error::Error::source(&err);
        while let Some(cause) = inner {
            text = format!("{text}: {cause}");
            inner = cause.source();
        }
        Self::Network(text)
    }
}

/// Onde procurar, e a chave que assina os instaladores.
pub struct Updater {
    client: Client,
    notices: Vec<String>,
    key: PublicKey,
    current: Version,
}

/// Uma versão mais nova que esta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub version: Version,
    url: String,
    signature: String,
}

/// Um instalador baixado e conferido.
pub struct Installer {
    version: Version,
    bytes: Vec<u8>,
}

#[derive(Deserialize)]
struct Notice {
    version: String,
    platforms: HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    signature: String,
    url: String,
}

impl Updater {
    /// `notices` são os endereços do aviso, e vale a versão mais nova entre eles (ADR 0022).
    /// `key` é a pública, em base64.
    pub fn new(notices: &[&str], key: &str, current: &str) -> Result<Self, UpdateError> {
        Self::build(notices, key, current, true)
    }

    fn build(
        notices: &[&str],
        key: &str,
        current: &str,
        https_only: bool,
    ) -> Result<Self, UpdateError> {
        // Quem chegar primeiro liga a criptografia: se já há uma, serve. É a mesma do iroh; a
        // outra é em C e exigiria instalar mais um programa pra compilar.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let bad = |what: &str| UpdateError::BadNotice(what.into());
        let key = text_of(key).ok_or_else(|| bad("a chave não é base64"))?;
        Ok(Self {
            client: Client::builder()
                .user_agent("jambo-talk-updater")
                .https_only(https_only)
                .connect_timeout(CONNECT)
                .read_timeout(STALL)
                .build()?,
            notices: notices.iter().map(|&notice| notice.into()).collect(),
            key: PublicKey::decode(&key).map_err(|_| bad("a chave não serve"))?,
            current: version(current)?,
        })
    }

    /// A versão publicada e, se ela é mais nova que esta, como baixar. Só falha se nenhum dos
    /// endereços servir.
    pub async fn check(&self) -> Result<(Version, Option<Found>), UpdateError> {
        let mut best: Option<(Version, Option<Found>)> = None;
        let mut failed = None;
        for notice in &self.notices {
            match self.ask(notice).await {
                Ok(new) if best.as_ref().is_none_or(|best| new.0 > best.0) => best = Some(new),
                Ok(_) => {}
                Err(err) => failed = Some(err),
            }
        }
        best.ok_or_else(|| {
            failed.unwrap_or_else(|| UpdateError::BadNotice("não há onde procurar".into()))
        })
    }

    async fn ask(&self, notice: &str) -> Result<(Version, Option<Found>), UpdateError> {
        let bytes = read(self.get(notice).await?, MAX_NOTICE, |_| {}).await?;
        self.newer(&bytes)
    }

    fn newer(&self, notice: &[u8]) -> Result<(Version, Option<Found>), UpdateError> {
        let mut notice: Notice =
            serde_json::from_slice(notice).map_err(|e| UpdateError::BadNotice(e.to_string()))?;
        let version = version(&notice.version)?;
        if version <= self.current {
            return Ok((version, None));
        }
        let mut names = ["windows-x86_64-nsis", "windows-x86_64"].into_iter();
        let platform = names
            .find_map(|name| notice.platforms.remove(name))
            .ok_or_else(|| UpdateError::BadNotice("não há instalador pra este Windows".into()))?;
        let found = Found {
            version: version.clone(),
            url: platform.url,
            signature: platform.signature,
        };
        Ok((version, Some(found)))
    }

    /// Baixa e confere. `progress` vai de 0 a 1, e pode não andar se o servidor não disser o
    /// tamanho.
    pub async fn download(
        &self,
        found: &Found,
        progress: impl FnMut(f32),
    ) -> Result<Installer, UpdateError> {
        let bytes = read(self.get(&found.url).await?, MAX_INSTALLER, progress).await?;
        self.verify(found, &bytes)?;
        Ok(Installer {
            version: found.version.clone(),
            bytes,
        })
    }

    async fn get(&self, url: &str) -> Result<Response, UpdateError> {
        Ok(self.client.get(url).send().await?.error_for_status()?)
    }

    /// O aviso não é assinado, mas o instalador é, com a versão junto: sem conferir as duas
    /// coisas, um aviso trocado faria o app voltar pra uma versão velha.
    fn verify(&self, found: &Found, bytes: &[u8]) -> Result<(), UpdateError> {
        let bad = || UpdateError::BadSignature;
        let signature = text_of(&found.signature).ok_or_else(bad)?;
        let signature = Signature::decode(&signature).map_err(|_| bad())?;
        self.key
            .verify(bytes, &signature, false)
            .map_err(|_| bad())?;
        if signed_version(signature.trusted_comment()) == Some(found.version.clone()) {
            Ok(())
        } else {
            Err(bad())
        }
    }
}

/// A versão que vai escrita na parte assinada: `version:0.1.3`, entre
/// outros campos separados por tab.
fn signed_version(comment: &str) -> Option<Version> {
    let mut fields = comment.split('\t');
    let text = fields.find_map(|field| field.strip_prefix("version:"))?;
    version(text).ok()
}

fn version(text: &str) -> Result<Version, UpdateError> {
    Version::parse(text.trim_start_matches('v'))
        .map_err(|_| UpdateError::BadNotice(format!("a versão {text:?} não faz sentido")))
}

async fn read(
    mut response: Response,
    most: usize,
    mut progress: impl FnMut(f32),
) -> Result<Vec<u8>, UpdateError> {
    let total = response.content_length().filter(|total| *total > 0);
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await? {
        if bytes.len() + part.len() > most {
            return Err(UpdateError::BadNotice("o arquivo é grande demais".into()));
        }
        bytes.extend_from_slice(&part);
        if let Some(total) = total {
            progress((bytes.len() as f32 / total as f32).min(1.0));
        }
    }
    Ok(bytes)
}

impl Installer {
    /// Abre o instalador. Depois disto o app tem que sair do grupo e fechar logo: é o
    /// instalador que abre a versão nova.
    pub fn run(&self) -> Result<(), UpdateError> {
        let file = self.save().map_err(|e| UpdateError::Disk(e.to_string()))?;
        let path = wide(&file.to_string_lossy());
        let args = wide(ARGS);
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(path.as_ptr()),
                PCWSTR(args.as_ptr()),
                None,
                SW_SHOWNORMAL,
            )
        };
        // Até 32 é erro, por tradição do Windows.
        match result.0 as isize {
            code if code <= 32 => Err(UpdateError::Launch(code)),
            _ => Ok(()),
        }
    }

    /// Numa pasta nova, que ninguém preparou antes.
    fn save(&self) -> std::io::Result<PathBuf> {
        let now = nanos(SystemTime::now());
        let dir = std::env::temp_dir().join(format!("{FOLDER}{}-{now}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join(format!("Jambo Talk {}.exe", self.version));
        let mut file = fs::File::create_new(&path)?;
        file.write_all(&self.bytes)?;
        file.sync_all()?;
        Ok(path)
    }
}

fn nanos(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// Apaga os instaladores que as atualizações passadas deixaram na pasta temporária: uns 17 MB cada.
/// Quem instala não consegue apagar o próprio arquivo, então quem limpa é o app, ao abrir.
pub fn sweep() {
    let swept = sweep_in(&std::env::temp_dir(), SystemTime::now());
    if swept > 0 {
        tracing::info!(
            quantos = swept,
            "apaguei instaladores de atualizações passadas"
        );
    }
}

/// Só mexe em pasta com o nome que o [`Installer::save`] dá, e nela só no instalador: se houver
/// outra coisa junto, a pasta e o resto ficam. Devolve quantos instaladores saíram.
fn sweep_in(temp: &Path, now: SystemTime) -> usize {
    let folders = fs::read_dir(temp).into_iter().flatten().flatten();
    let mut swept = 0;
    for folder in folders {
        let is_old = folder
            .file_name()
            .to_str()
            .and_then(saved_at)
            .is_some_and(|at| {
                nanos(now)
                    .checked_sub(at)
                    .is_some_and(|age| age > STILL_FRESH.as_nanos())
            });
        // Um atalho pra outra pasta não conta como pasta aqui.
        if !is_old || !folder.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        for file in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
            let name = file.file_name();
            let ours = name
                .to_str()
                .is_some_and(|name| name.starts_with("Jambo Talk ") && name.ends_with(".exe"));
            if !ours {
                continue;
            }
            match fs::remove_file(file.path()) {
                Ok(()) => swept += 1,
                // Fica pra próxima vez que o app abrir.
                Err(err) => tracing::debug!("um instalador antigo não saiu: {err}"),
            }
        }
        // Só sai se ficou vazia.
        let _ = fs::remove_dir(folder.path());
    }
    swept
}

/// Quando a pasta `jambo-talk-<processo>-<hora>` foi criada. `None` se o nome não é desses.
fn saved_at(folder: &str) -> Option<u128> {
    let (process, at) = folder.strip_prefix(FOLDER)?.split_once('-')?;
    process.parse::<u32>().ok()?;
    at.parse().ok()
}

fn text_of(base64: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(base64.len() / 4 * 3);
    let text = base64.trim().trim_end_matches('=').as_bytes();
    for four in text.chunks(4) {
        let mut all = 0;
        for c in four {
            let value = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            all = all << 6 | u32::from(value);
        }
        if four.len() == 1 {
            return None;
        }
        all <<= 6 * (4 - four.len());
        bytes.extend(&all.to_be_bytes()[1..four.len()]);
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::photo::base64;

    /// A chave e a assinatura de exemplo do próprio minisign, pro texto `test`.
    const KEY: &str = "untrusted comment: minisign public key E7620F1842B4E81F
RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    const SIGNATURE: &str = "untrusted comment: signature from minisign secret key
RUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=
trusted comment: timestamp:1633700835\tfile:test\tprehashed
wLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";

    /// O aviso e a chave de verdade, da v0.1.3.
    const NOTICE: &str =
        "https://github.com/nikolasyan/jambo-talk/releases/latest/download/latest.json";
    const OUR_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDExODE3QjE2MjM3NzFCN0QKUldSOUczY2pGbnVCRVdpKzNGUkppR0d1RndnRnN1bUtTVlgxUk9kWTVsS0p4VGM0b3VvU1NXSDIK";
    const OUR_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSOUczY2pGbnVCRVloL0V1Nkg4a1Z3OWsxa2gvMDFpa05ZallWdWRMYlFIMDQ0NGEwcHkyMlZsNTBZUE5IMXFHeVpIdEZxZWxQWWRkWFYxM2pnc21Sano4d3EyREp1eFFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3OTc3NjY1CWZpbGU6SmFtYm8gVGFsa18wLjEuM194NjQtc2V0dXAuZXhlCXZlcnNpb246MC4xLjMKTXcyRStaMEdWNWQ1V0hIQ2U5UG9IUlZwNGQ3VmNQZml2WEdIZTRtQ3JpbVIwOS9JSE0zQXZjWkVUeFhXNWl6eTcySUc3dlVqVG5PeTF0cmpJWFh4QkE9PQo=";

    fn updater(notice: &str, current: &str) -> Updater {
        let key = base64(KEY.as_bytes());
        Updater::build(&[notice], &key, current, false).unwrap()
    }

    fn found(version: &str) -> Found {
        Found {
            version: Version::parse(version).unwrap(),
            url: String::new(),
            signature: base64(SIGNATURE.as_bytes()),
        }
    }

    fn notice(version: &str, platform: &str) -> Vec<u8> {
        let platforms = serde_json::json!({ platform: { "signature": "x", "url": "u" } });
        serde_json::json!({ "version": version, "notes": "", "platforms": platforms })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn so_uma_versao_mais_nova_vale() {
        let ours = updater("", "0.1.3");
        let find = |version| ours.newer(&notice(version, "windows-x86_64"));
        for old in ["0.1.3", "0.1.2", "0.1.3-beta.1"] {
            let published = Version::parse(old).unwrap();
            assert_eq!(find(old), Ok((published, None)), "{old}");
        }
        for new in ["0.2.0", "v1.0.0", "0.1.10"] {
            let (published, found) = find(new).unwrap();
            assert_eq!(found.unwrap().version, published, "{new}");
        }
        assert!(matches!(find("nova"), Err(UpdateError::BadNotice(_))));
        let mac = ours.newer(&notice("9.0.0", "darwin-aarch64"));
        assert!(matches!(mac, Err(UpdateError::BadNotice(_))));
        assert!(matches!(
            ours.newer(b"<html>"),
            Err(UpdateError::BadNotice(_))
        ));
    }

    #[test]
    fn a_assinatura_tem_que_ser_do_arquivo_e_da_versao() {
        let ours = updater("", "0.1.3");
        let signature = Signature::decode(SIGNATURE).unwrap();
        assert!(ours.key.verify(b"test", &signature, false).is_ok());
        assert!(ours.key.verify(b"tesT", &signature, false).is_err());
        // Assinada de verdade, mas sem dizer de que versão é.
        let result = ours.verify(&found("9.0.0"), b"test");
        assert_eq!(result, Err(UpdateError::BadSignature));

        // A nossa, publicada, diz a versão.
        assert!(Updater::new(&[NOTICE], OUR_KEY, "0.1.3").is_ok());
        let text = text_of(OUR_SIGNATURE).unwrap();
        let comment = Signature::decode(&text).unwrap();
        let signed = signed_version(comment.trusted_comment());
        assert_eq!(signed, Some(Version::new(0, 1, 3)));
        assert_eq!(signed_version("timestamp:1\tfile:version:9"), None);
    }

    /// Um servidor neste PC que dá sempre a mesma resposta.
    async fn serve(answer: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut asked = [0; 1024];
                let _ = stream.read(&mut asked).await;
                let _ = stream.write_all(&answer).await;
            }
        });
        url
    }

    fn page(status: &str, body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        [head.as_bytes(), body].concat()
    }

    #[tokio::test]
    async fn baixar_conta_o_andamento_e_recusa_o_que_nao_e_nosso() {
        let url = serve(page("200 OK", &notice("0.2.0", "windows-x86_64-nsis"))).await;
        let (_, there) = updater(&url, "0.1.3").check().await.unwrap();
        assert_eq!(there.unwrap().version, Version::new(0, 2, 0));

        let fake = Found {
            url: serve(page("200 OK", &[7; 100_000])).await,
            ..found("0.2.0")
        };
        let mut steps = Vec::new();
        let ours = updater("", "0.1.3");
        let result = ours.download(&fake, |part| steps.push(part)).await;
        assert_eq!(result.err(), Some(UpdateError::BadSignature));
        assert_eq!(steps.last(), Some(&1.0));
        assert!(steps.is_sorted());
    }

    #[tokio::test]
    async fn com_dois_enderecos_vale_a_versao_mais_nova() {
        let there = |version| serve(page("200 OK", &notice(version, "windows-x86_64")));
        let (old, new) = (there("0.2.3").await, there("0.2.4").await);
        let gone = serve(page("404 Not Found", b"")).await;
        let broken = serve(page("200 OK", b"<html>")).await;
        let key = base64(KEY.as_bytes());
        for (notices, version) in [
            ([&new, &old], "0.2.4"),
            ([&old, &new], "0.2.4"),
            // O endereço novo ainda não existe, ou o antigo já fechou.
            ([&gone, &old], "0.2.3"),
            ([&new, &gone], "0.2.4"),
            ([&broken, &old], "0.2.3"),
        ] {
            let notices = notices.map(String::as_str);
            let ours = Updater::build(&notices, &key, "0.2.2", false).unwrap();
            let (published, found) = ours.check().await.unwrap();
            assert_eq!(published.to_string(), version);
            assert_eq!(found.unwrap().version, published);
        }
        let ours = Updater::build(&[&gone, &gone], &key, "0.2.2", false).unwrap();
        assert!(matches!(ours.check().await, Err(UpdateError::Network(_))));
    }

    #[tokio::test]
    async fn servidor_com_problema_diz_o_motivo() {
        let missing = updater(&serve(page("404 Not Found", b"")).await, "0.1.3");
        assert!(
            matches!(missing.check().await, Err(UpdateError::Network(why)) if why.contains("404"))
        );

        let mut cut = page("200 OK", &[7; 1_000]);
        cut.truncate(500);
        let cut = updater(&serve(cut).await, "0.1.3").check().await;
        assert!(matches!(cut, Err(UpdateError::Network(_))), "{cut:?}");

        let huge = updater(
            &serve(page("200 OK", &vec![b' '; MAX_NOTICE + 1])).await,
            "0.1.3",
        );
        assert!(matches!(huge.check().await, Err(UpdateError::BadNotice(_))));

        let nobody = updater("http://127.0.0.1:9/x", "0.1.3").check().await;
        assert!(matches!(nobody, Err(UpdateError::Network(_))));

        // Fora dos testes, só vale endereço protegido.
        let open = serve(page("200 OK", b"")).await;
        let strict = Updater::new(&[&open], OUR_KEY, "0.1.3").unwrap();
        assert!(matches!(strict.check().await, Err(UpdateError::Network(_))));
    }

    #[tokio::test]
    #[ignore = "usa a internet"]
    async fn o_aviso_publicado_serve() {
        let old = Updater::new(&[NOTICE], OUR_KEY, "0.0.1").unwrap();
        let (_, found) = old.check().await.unwrap();
        let found = found.expect("há uma publicada");
        assert!(found
            .url
            .starts_with("https://github.com/nikolasyan/jambo-talk/"));
        let text = text_of(&found.signature).unwrap();
        let signature = Signature::decode(&text).unwrap();
        let signed = signed_version(signature.trusted_comment());
        assert_eq!(signed, Some(found.version));
    }

    #[test]
    fn os_instaladores_antigos_saem_e_so_eles() {
        let temp = std::env::temp_dir().join(format!("jambo-limpeza-{}", std::process::id()));
        let now = SystemTime::now();
        let put = |folder: &str, file: &str| {
            let path = temp.join(folder).join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"nada").unwrap();
            path
        };
        let ago = |secs| nanos(now - Duration::from_secs(secs));
        let hour = STILL_FRESH.as_secs();
        let old = put(
            &format!("{FOLDER}77-{}", ago(hour + 60)),
            "Jambo Talk 0.2.4.exe",
        );
        let with_more = format!("{FOLDER}78-{}", ago(hour * 48));
        let beside = put(&with_more, "foto.png");
        let old_too = put(&with_more, "Jambo Talk 0.2.0.exe");
        let kept = [
            // Pode estar instalando agora.
            put(
                &format!("{FOLDER}79-{}", ago(hour - 60)),
                "Jambo Talk 0.2.5.exe",
            ),
            // Com a hora do PC errada, não dá pra saber.
            put(
                &format!("{FOLDER}80-{}", nanos(now) * 2),
                "Jambo Talk 0.2.5.exe",
            ),
            // Não são nossas.
            put("jambo-talk-notas", "Jambo Talk 0.2.0.exe"),
            put(&format!("{FOLDER}x-1"), "Jambo Talk 0.2.0.exe"),
            put("outro-programa-1-1", "Jambo Talk 0.2.0.exe"),
            beside,
        ];
        assert_eq!(sweep_in(&temp, now), 2);
        assert!(!old.parent().unwrap().exists() && !old_too.exists());
        assert!(kept.iter().all(|path| path.exists()));
        assert_eq!(sweep_in(&temp, now), 0);
        assert_eq!(sweep_in(&temp.join("não existe"), now), 0);
        fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn o_instalador_vai_pra_uma_pasta_so_dele() {
        let installer = Installer {
            version: Version::new(0, 2, 0),
            bytes: b"nada".to_vec(),
        };
        let (one, two) = (installer.save().unwrap(), installer.save().unwrap());
        assert_ne!(one.parent(), two.parent());
        // A limpeza reconhece a pasta.
        let folder = one.parent().unwrap().file_name().unwrap();
        assert!(saved_at(folder.to_str().unwrap()).is_some());
        assert_eq!(fs::read(&one).unwrap(), b"nada");
        for path in [one, two] {
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }
}
