//! Os ajustes das versões com navegador, lidos direto do disco e sem mudar nada lá.
//!
//! Eles ficavam no `localStorage` do WebView2, um banco LevelDB: arquivos `.log` (o mais
//! recente, em ordem) e `.ldb` (tabelas prontas). Aqui se lê só o que o app gravava. Cada
//! registro tem um número que só cresce, então vale o maior, venha de que arquivo vier.
//!
//! Os aparelhos escolhidos são outro caso: o navegador guardava um embaralhado do id do
//! Windows com um segredo próprio (o sal). Com o sal em mãos, dá pra embaralhar os
//! aparelhos de agora do mesmo jeito e ver qual bate.
//!
//! O formato veio do código do LevelDB e do Chromium, e foi conferido em 24/12/2026 com uma pasta
//! gravada pelo Edge 159, que usa o mesmo motor. Falta uma pasta da própria versão antiga: o
//! caminho dela segue marcado com "(supor)".

use std::{collections::HashMap, fs, io, path::Path};

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::settings::{Device, Listed};

/// De onde a página do app era servida: no Windows, o Tauri 2 usa o primeiro se ninguém mudar.
const ORIGINS: [&str; 2] = ["http://tauri.localhost", "https://tauri.localhost"];

/// Um arquivo do banco maior que isso não é nosso: os ajustes têm uns 2 KB.
const MAX_FILE: u64 = 32 * 1024 * 1024;

/// Tudo o que se lê e se descomprime, somado. Um arquivo estragado pode pedir muito mais.
const MAX_WORK: usize = 64 * 1024 * 1024;

const MAX_KEY: usize = 1024;
const MAX_VALUE: usize = 1024 * 1024;
const MAX_ITEMS: usize = 64;

/// O que a versão antiga tinha salvo, pela chave (`jambo.settings`...).
pub(crate) type Items = HashMap<String, String>;

/// Lê o `localStorage`. `profile` é a pasta `EBWebView\Default` (supor). Vazio se a versão
/// antiga nunca rodou neste PC. O segundo valor diz se alguma parte estava estragada e foi
/// pulada.
pub(crate) fn read_items(profile: &Path) -> io::Result<(Items, bool)> {
    let mut found = Reader::default();
    let dir = match fs::read_dir(profile.join("Local Storage").join("leveldb")) {
        Ok(dir) => dir,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok((Items::new(), false)),
        Err(err) => return Err(err),
    };
    for file in dir {
        let path = file?.path();
        let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(kind, "log" | "ldb" | "sst") {
            continue;
        }
        let data = read_small(&path)?;
        if found.spend(data.len()).is_none() {
            found.damaged = true;
        } else if kind == "log" {
            found.log(&data);
        } else {
            found.table(&data);
        }
    }
    Ok(found.finish())
}

fn read_small(path: &Path) -> io::Result<Vec<u8>> {
    if fs::metadata(path)?.len() > MAX_FILE {
        return Err(io::Error::other("arquivo grande demais"));
    }
    fs::read(path)
}

/// `_` + origem + zero + o nome do item. O resto do banco não interessa.
fn item_name(key: &[u8]) -> Option<String> {
    let rest = ORIGINS.iter().find_map(|origin| {
        key.strip_prefix(b"_")?
            .strip_prefix(origin.as_bytes())?
            .strip_prefix(b"\0")
    })?;
    text(rest).filter(|name| name.starts_with("jambo."))
}

/// Um texto do navegador: o primeiro byte diz se é Latin-1 (1) ou UTF-16 (0).
fn text(data: &[u8]) -> Option<String> {
    let (kind, body) = data.split_first()?;
    match kind {
        1 => Some(body.iter().map(|b| char::from(*b)).collect()),
        0 => {
            let (pairs, _) = body.as_chunks::<2>();
            let units = pairs.iter().map(|p| u16::from_le_bytes(*p));
            String::from_utf16(&units.collect::<Vec<_>>()).ok()
        }
        _ => None,
    }
}

/// O que já se achou nos arquivos. De cada item fica só a gravação mais nova.
struct Reader {
    /// O número da gravação e o valor, ou `None` se foi apagado.
    newest: HashMap<String, (u64, Option<Vec<u8>>)>,
    /// Alguma parte não abriu.
    damaged: bool,
    /// O fim de um `.log` faltava. É normal se o app fechou no meio de uma gravação.
    cut: bool,
    /// Quanto ainda pode ler e descomprimir.
    work: usize,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            newest: HashMap::new(),
            damaged: false,
            cut: false,
            work: MAX_WORK,
        }
    }
}

impl Reader {
    /// Conta o trabalho. `None` se passou do teto, e daí em diante nada mais é lido.
    fn spend(&mut self, bytes: usize) -> Option<()> {
        let left = self.work.checked_sub(bytes);
        self.work = left.unwrap_or(0);
        left.map(|_| ())
    }

    fn keep(&mut self, seq: u64, key: &[u8], value: Option<&[u8]>) {
        if key.len() > MAX_KEY {
            return; // Não é nosso.
        }
        let Some(name) = item_name(key) else {
            return;
        };
        let full = self.newest.len() >= MAX_ITEMS && !self.newest.contains_key(&name);
        if full || value.is_some_and(|v| v.len() > MAX_VALUE) {
            self.damaged = true;
            return;
        }
        let old = self.newest.get(&name).map(|(seq, _)| *seq);
        if old.is_none_or(|old| seq >= old) {
            self.newest.insert(name, (seq, value.map(<[u8]>::to_vec)));
        }
    }

    fn finish(self) -> (Items, bool) {
        let mut damaged = self.damaged || self.cut && self.newest.is_empty();
        let mut items = Items::new();
        for (name, (_, value)) in self.newest {
            let Some(value) = value else {
                continue;
            };
            match text(&value) {
                Some(value) => drop(items.insert(name, value)),
                None => damaged = true,
            }
        }
        (items, damaged)
    }
}

/// Lê um pedaço de bytes sem nunca passar do fim.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn byte(&mut self) -> Option<u8> {
        self.array::<1>().map(|[b]| b)
    }

    /// Número de tamanho variável: 7 bits por byte.
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }

    fn size(&mut self) -> Option<usize> {
        usize::try_from(self.varint()?).ok()
    }

    /// Bytes com o tamanho na frente.
    fn slice(&mut self) -> Option<&'a [u8]> {
        let n = self.size()?;
        self.take(n)
    }
}

/// A conferência do LevelDB: CRC-32C, embaralhado.
fn crc(parts: [&[u8]; 2]) -> u32 {
    let mut crc = !0u32;
    for byte in parts.into_iter().flatten() {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x82f6_3b78 & (crc & 1).wrapping_neg());
        }
    }
    (!crc).rotate_right(15).wrapping_add(0xa282_ead8)
}

const BLOCK: usize = 32 * 1024;

impl Reader {
    /// O `.log`: blocos de 32 KB, com registros que podem passar de um bloco pro outro. Um
    /// registro cortado (o app fechou no meio) ou estragado é pulado.
    fn log(&mut self, data: &[u8]) {
        let mut open: Option<Vec<u8>> = None;
        let blocks = data.chunks(BLOCK);
        let last = blocks.len().saturating_sub(1);
        for (n, block) in blocks.enumerate() {
            let mut block = Bytes(block);
            while let Some((check, size, kind)) = log_header(&mut block) {
                if (size, kind) == (0, 0) {
                    break; // O resto do bloco é zero.
                }
                let Some(body) = block.take(size) else {
                    if n == last {
                        self.cut = true;
                    } else {
                        self.damaged = true;
                    }
                    break;
                };
                if check != crc([&[kind], body]) {
                    self.damaged = true;
                    open = None;
                    continue;
                }
                match kind {
                    1 => self.batch(body),
                    2 => open = Some(body.to_vec()),
                    3 | 4 => {
                        let Some(mut record) = open.take() else {
                            self.damaged = true; // Falta o começo.
                            continue;
                        };
                        record.extend(body);
                        if kind == 4 {
                            self.batch(&record);
                        } else {
                            open = Some(record);
                        }
                    }
                    _ => {
                        self.damaged = true;
                        break;
                    }
                }
            }
        }
        self.cut |= open.is_some();
    }

    /// Várias gravações de uma vez, com números seguidos.
    fn batch(&mut self, record: &[u8]) {
        let mut record = Bytes(record);
        let mut read = || {
            let first = u64::from_le_bytes(record.array()?);
            let count = u32::from_le_bytes(record.array()?);
            for n in 0..count {
                let seq = first.checked_add(n.into())?;
                let written = record.byte()? == 1;
                let key = record.slice()?;
                let value = if written { Some(record.slice()?) } else { None };
                self.keep(seq, key, value);
            }
            Some(())
        };
        if read().is_none() {
            self.damaged = true;
        }
    }
}

fn log_header(block: &mut Bytes) -> Option<(u32, usize, u8)> {
    let check = u32::from_le_bytes(block.array()?);
    let size = u16::from_le_bytes(block.array()?);
    Some((check, size.into(), block.byte()?))
}

const MAGIC: u64 = 0xdb47_7524_8b80_fb57;

impl Reader {
    /// O `.ldb`: o fim do arquivo aponta pro índice, e o índice pra cada bloco.
    fn table(&mut self, data: &[u8]) {
        let Some(index) = self.index(data) else {
            self.damaged = true;
            return;
        };
        let whole = walk(&index, |_, handle| {
            let block = self.block(data, &mut Bytes(handle));
            let whole = block.and_then(|block| {
                walk(&block, |key, value| {
                    // Os últimos 8 bytes da chave são o número e o tipo da gravação.
                    if let Some((key, tag)) = key.split_last_chunk::<8>() {
                        let tag = u64::from_le_bytes(*tag);
                        self.keep(tag >> 8, key, (tag & 0xff == 1).then_some(value));
                    }
                })
            });
            if whole.is_none() {
                self.damaged = true;
            }
        });
        if whole.is_none() {
            self.damaged = true;
        }
    }

    fn index(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let footer = data.get(data.len().checked_sub(48)?..)?;
        let (mut handles, magic) = (Bytes(&footer[..40]), Bytes(&footer[40..]).array()?);
        if u64::from_le_bytes(magic) != MAGIC {
            return None;
        }
        handles.varint()?; // Um índice que não usamos: onde começa e o tamanho.
        handles.varint()?;
        self.block(data, &mut handles)
    }

    fn block(&mut self, data: &[u8], handle: &mut Bytes) -> Option<Vec<u8>> {
        let (start, size) = (handle.size()?, handle.size()?);
        let mut rest = Bytes(data.get(start..)?);
        let body = rest.take(size)?;
        self.spend(size)?;
        let kind = rest.byte()?;
        if u32::from_le_bytes(rest.array()?) != crc([body, &[kind]]) {
            return None;
        }
        match kind {
            0 => Some(body.to_vec()),
            1 => {
                self.spend(Bytes(body).size()?)?;
                unsnappy(body)
            }
            _ => None,
        }
    }
}

/// Mostra cada chave e valor de um bloco. As chaves vêm em ordem, cada uma dizendo quanto
/// aproveita da anterior. `None` se o bloco está estragado.
fn walk(block: &[u8], mut each: impl FnMut(&[u8], &[u8])) -> Option<()> {
    let restarts = Bytes(block.get(block.len().checked_sub(4)?..)?).array()?;
    let tail = (u32::from_le_bytes(restarts) as usize)
        .checked_mul(4)?
        .checked_add(4)?;
    let mut rest = Bytes(block.get(..block.len().checked_sub(tail)?)?);
    let mut key = Vec::new();
    while !rest.0.is_empty() {
        let (shared, new, size) = (rest.size()?, rest.size()?, rest.size()?);
        if shared > key.len() {
            return None;
        }
        key.truncate(shared);
        key.extend(rest.take(new)?);
        each(&key, rest.take(size)?);
    }
    Some(())
}

/// Descomprime Snappy: trechos literais e cópias do que já saiu.
fn unsnappy(data: &[u8]) -> Option<Vec<u8>> {
    let mut data = Bytes(data);
    let size = data.size().filter(|n| *n as u64 <= MAX_FILE)?;
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let little = |bytes: &[u8]| bytes.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b));
    while let Some(tag) = data.byte() {
        let high = usize::from(tag >> 2);
        let (len, offset) = match tag & 3 {
            0 => {
                let len = match high {
                    0..=59 => high,
                    _ => little(data.take(high - 59)?),
                };
                out.extend(data.take(len.checked_add(1)?)?);
                continue;
            }
            1 => ((high & 7) + 4, (high >> 3) << 8 | usize::from(data.byte()?)),
            2 => (high + 1, little(data.take(2)?)),
            _ => (high + 1, little(data.take(4)?)),
        };
        let start = out.len().checked_sub(offset).filter(|_| offset > 0)?;
        if out.len() + len > size {
            return None;
        }
        // Um por um: a cópia pode incluir o que ela mesma acabou de escrever.
        for i in start..start + len {
            out.push(out[i]);
        }
    }
    (out.len() == size).then_some(out)
}

/// Os aparelhos escolhidos na versão antiga, ainda pelo id do navegador.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OldDevices {
    pub(crate) mic: Option<String>,
    pub(crate) cam: Option<String>,
    pub(crate) speaker: Option<String>,
    /// Não vão pro arquivo: a cada abertura são lidos de novo do navegador.
    #[serde(skip)]
    pub(crate) salts: Vec<String>,
}

/// Os mesmos aparelhos pelo id do Windows, quando deu pra reconhecer.
pub(crate) struct Found {
    pub mic: Option<String>,
    pub cam: Option<String>,
    pub speaker: Option<String>,
    /// Alguma escolha ficou pra trás.
    pub lost: bool,
}

impl OldDevices {
    pub(crate) fn new(
        profile: &Path,
        mic: Option<String>,
        cam: Option<String>,
        speaker: Option<String>,
    ) -> Option<Self> {
        // Estes dois são o padrão do Windows com outro nome.
        let chosen = |id: Option<String>| {
            id.filter(|id| !matches!(id.as_str(), "" | "default" | "communications"))
        };
        let (mic, cam, speaker) = (chosen(mic), chosen(cam), chosen(speaker));
        if mic.is_none() && cam.is_none() && speaker.is_none() {
            return None;
        }
        Some(Self {
            mic,
            cam,
            speaker,
            salts: read_salts(profile),
        })
    }

    /// Procura cada escolha na lista do tipo dela. Só gasta a escolha se a lista foi lida e
    /// tem algum aparelho: sem isso não há com o que comparar, e ela espera a próxima.
    pub(crate) fn find(&mut self, listed: &Listed) -> Found {
        let mut lost = false;
        let salts = &self.salts;
        let mut find = |old: &mut Option<String>, list: &Option<Vec<Device>>| {
            let list = list.as_ref().filter(|list| !list.is_empty())?;
            let old = old.take()?;
            let same = list.iter().find(|d| is_same(salts, &old, &d.id));
            lost |= same.is_none();
            same.map(|d| d.id.clone())
        };
        Found {
            mic: find(&mut self.mic, &listed.mics),
            cam: find(&mut self.cam, &listed.cams),
            speaker: find(&mut self.speaker, &listed.speakers),
            lost,
        }
    }

    /// Todas as escolhas já foram procuradas.
    pub(crate) fn is_spent(&self) -> bool {
        self.mic.is_none() && self.cam.is_none() && self.speaker.is_none()
    }
}

fn is_same(salts: &[String], old: &str, id: &str) -> bool {
    salts.iter().any(|salt| {
        ORIGINS
            .iter()
            .any(|origin| scramble(origin, id, salt) == old)
    })
}

/// O id que o navegador mostrava pra página: HMAC-SHA256 do id do Windows com o sal, com a
/// origem de chave (`content/browser/media/media_devices_util.cc`).
fn scramble(origin: &str, id: &str, salt: &str) -> String {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(origin.as_bytes()) else {
        return String::new(); // Não acontece: o HMAC aceita chave de qualquer tamanho.
    };
    mac.update(id.as_bytes());
    mac.update(salt.as_bytes());
    let bytes = mac.finalize().into_bytes();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Os sais que podem ter sido usados: o geral, no arquivo de preferências, e o de cada
/// origem, num banco SQLite pequeno. Sem nenhum, os aparelhos voltam ao padrão.
pub(crate) fn read_salts(profile: &Path) -> Vec<String> {
    let mut salts = Vec::new();
    if let Ok(data) = read_small(&profile.join("Preferences")) {
        let prefs: serde_json::Value = serde_json::from_slice(&data).unwrap_or_default();
        let salt = prefs["media"]["device_id_salt"].as_str();
        salts.extend(salt.map(str::to_owned));
    }
    for name in ["MediaDeviceSalts", "MediaDeviceSalts-wal"] {
        if let Ok(data) = read_small(&profile.join(name)) {
            salts.extend(salts_in(&data).into_iter().take(MAX_ITEMS));
        }
    }
    salts
}

/// Procura as linhas da nossa origem sem abrir o SQLite: numa linha, o endereço, a hora (8
/// bytes) e o sal, em hexadecimal, ficam um depois do outro.
fn salts_in(data: &[u8]) -> Vec<String> {
    let mut salts = Vec::new();
    for origin in ORIGINS {
        let mark = format!("{origin}/");
        for at in 0..data.len() {
            let Some(rest) = data[at..].strip_prefix(mark.as_bytes()) else {
                continue;
            };
            let salt = rest.iter().skip(8).take(32);
            if salt.len() == 32 && salt.clone().all(u8::is_ascii_hexdigit) {
                salts.push(salt.map(|b| char::from(*b)).collect());
            }
        }
    }
    salts
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::settings::Devices;

    fn varint(mut n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while n >= 0x80 {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
        out
    }

    fn sized(data: &[u8]) -> Vec<u8> {
        [varint(data.len()), data.to_vec()].concat()
    }

    fn key(name: &str) -> Vec<u8> {
        [b"_http://tauri.localhost\0\x01", name.as_bytes()].concat()
    }

    fn latin(value: &str) -> Vec<u8> {
        [&[1], value.as_bytes()].concat()
    }

    fn batch(seq: u64, writes: &[(&str, Option<Vec<u8>>)]) -> Vec<u8> {
        let mut out = seq.to_le_bytes().to_vec();
        out.extend((writes.len() as u32).to_le_bytes());
        for (name, value) in writes {
            out.push(value.is_some().into());
            out.extend(sized(&key(name)));
            out.extend(value.as_ref().map(|v| sized(v)).unwrap_or_default());
        }
        out
    }

    /// Escreve como o LevelDB, partindo o que não cabe no bloco.
    fn log(records: &[Vec<u8>]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        for record in records {
            let mut rest = &record[..];
            let mut first = true;
            loop {
                let mut room = BLOCK - out.len() % BLOCK;
                if room < 7 {
                    out.extend(vec![0; room]);
                    room = BLOCK;
                }
                let (part, more) = rest.split_at(rest.len().min(room - 7));
                let kind = match (first, more.is_empty()) {
                    (true, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                    (false, true) => 4,
                };
                out.extend(crc([&[kind], part]).to_le_bytes());
                out.extend((part.len() as u16).to_le_bytes());
                out.push(kind);
                out.extend(part);
                (rest, first) = (more, false);
                if rest.is_empty() {
                    break;
                }
            }
        }
        out
    }

    fn block(pairs: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut before: &[u8] = &[];
        for (key, value) in pairs {
            let shared = before.iter().zip(key).take_while(|(a, b)| a == b).count();
            for n in [shared, key.len() - shared, value.len()] {
                out.extend(varint(n));
            }
            out.extend(&key[shared..]);
            out.extend(value);
            before = key;
        }
        out.extend([0; 4]);
        out.extend(1u32.to_le_bytes());
        out
    }

    /// Comprime do jeito mais bobo que ainda usa uma cópia.
    fn snappy(data: &[u8]) -> Vec<u8> {
        let mut out = varint(data.len());
        let mut at = 0;
        while at < data.len() {
            let same = (4..=60.min(data.len() - at))
                .rev()
                .find(|n| at >= *n && data[at - n..at] == data[at..at + n]);
            if let Some(n) = same {
                out.push(((n - 1) << 2 | 2) as u8);
                out.extend((n as u16).to_le_bytes());
                at += n;
            } else {
                out.extend([0, data[at]]);
                at += 1;
            }
        }
        out
    }

    fn table(entries: &[(&str, u64, Option<Vec<u8>>)], compress: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut add = |body: Vec<u8>| {
            let kind = u8::from(compress);
            let body = if compress { snappy(&body) } else { body };
            let handle = [varint(out.len()), varint(body.len())].concat();
            out.extend(&body);
            out.push(kind);
            out.extend(crc([&body, &[kind]]).to_le_bytes());
            handle
        };
        let pairs: Vec<_> = entries
            .iter()
            .map(|(name, seq, value)| {
                let tag = seq << 8 | u64::from(value.is_some());
                let key = [key(name), tag.to_le_bytes().to_vec()].concat();
                (key, value.clone().unwrap_or_default())
            })
            .collect();
        let data = add(block(&pairs));
        let meta = add(block(&[]));
        let index = add(block(&[(b"z".to_vec(), data)]));
        let mut footer = [meta, index].concat();
        footer.resize(40, 0);
        out.extend(footer);
        out.extend(MAGIC.to_le_bytes());
        out
    }

    /// Uma pasta do navegador com estes itens, como a versão antiga deixaria.
    pub(crate) fn old_profile(items: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("Local Storage").join("leveldb");
        fs::create_dir_all(&db).unwrap();
        let writes: Vec<_> = items.iter().map(|(k, v)| (*k, Some(latin(v)))).collect();
        fs::write(db.join("000003.log"), log(&[batch(1, &writes)])).unwrap();
        dir
    }

    #[test]
    fn a_conferencia_bate_com_a_do_leveldb() {
        // Valor conhecido do CRC-32C de "123456789", já embaralhado.
        let known = 0xe306_9283_u32;
        let masked = known.rotate_right(15).wrapping_add(0xa282_ead8);
        assert_eq!(crc([b"12345", b"6789"]), masked);
    }

    #[test]
    fn vale_a_gravacao_mais_nova_de_qualquer_arquivo() {
        let dir = old_profile(&[]);
        let db = dir.path().join("Local Storage").join("leveldb");
        let one = |name, seq, value| (name, seq, Some(latin(value)));
        let old = [one("jambo.a", 1, "velho"), one("jambo.b", 2, "da tabela")];
        fs::write(db.join("000005.ldb"), table(&old, false)).unwrap();
        let newer = [
            one("jambo.a", 9, "novo novo novo novo"),
            one("jambo.c", 4, "x"),
        ];
        fs::write(db.join("000006.ldb"), table(&newer, true)).unwrap();
        let log = log(&[
            batch(5, &[("jambo.a", Some(latin("meio")))]),
            batch(10, &[("jambo.c", None), ("outra.coisa", Some(latin("x")))]),
        ]);
        fs::write(db.join("000007.log"), log).unwrap();
        fs::write(db.join("MANIFEST-000001"), "não é banco").unwrap();
        let (items, damaged) = read_items(dir.path()).unwrap();
        assert!(!damaged);
        let expected = [("jambo.a", "novo novo novo novo"), ("jambo.b", "da tabela")];
        assert_eq!(items, expected.map(|(k, v)| (k.into(), v.into())).into());
    }

    #[test]
    fn registro_que_atravessa_blocos_e_texto_com_acento() {
        let long = "ç".repeat(50_000);
        let wide: Vec<u8> = long.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let wide = [vec![0], wide].concat();
        let data = log(&[
            batch(1, &[("jambo.a", Some(wide))]),
            batch(2, &[("jambo.b", Some(vec![1, 0xe7]))]),
        ]);
        let mut found = Reader::default();
        found.log(&data);
        let (items, damaged) = found.finish();
        assert_eq!(items["jambo.a"], long);
        assert_eq!(items["jambo.b"], "ç");
        assert!(!damaged);
    }

    #[test]
    fn arquivo_cortado_ou_estragado_nao_derruba_nem_inventa() {
        let good = batch(1, &[("jambo.a", Some(latin("certo")))]);
        let bad = batch(2, &[("jambo.a", Some(latin("cortado no meio")))]);
        let whole = log(&[good.clone(), bad]);
        for end in log(std::slice::from_ref(&good)).len()..whole.len() {
            let mut found = Reader::default();
            found.log(&whole[..end]);
            let (items, damaged) = found.finish();
            assert_eq!(items["jambo.a"], "certo", "{end}");
            assert!(!damaged, "o app fechou no meio da gravação: é normal");
        }
        let table = table(&[("jambo.a", 1, Some(latin("certo certo")))], true);
        for i in 0..table.len() {
            let mut broken = table.clone();
            broken[i] ^= 0xff;
            Reader::default().table(&broken);
            let mut cut = Reader::default();
            cut.table(&table[..i]);
            assert!(cut.damaged, "{i}");
        }
        for i in 0..200u8 {
            unsnappy(&[60, i, 1, 2, 3, i, 9, i]);
        }
    }

    #[test]
    fn um_byte_estragado_em_qualquer_lugar_nunca_perde_calado() {
        let good = log(&[batch(1, &[("jambo.a", Some(latin("certo")))])]);
        for i in 0..good.len() {
            let mut broken = good.clone();
            broken[i] ^= 1;
            let mut found = Reader::default();
            found.log(&broken);
            let (items, damaged) = found.finish();
            assert!(items.is_empty() && damaged, "{i}");
        }
        // O resto do bloco em zeros é o fim, e não um defeito.
        let mut found = Reader::default();
        found.log(&[good, vec![0; 100]].concat());
        let (items, damaged) = found.finish();
        assert!(items.len() == 1 && !damaged);
    }

    /// Um bloco em que cada chave aproveita 20 mil letras da anterior.
    fn greedy(times: usize) -> Vec<u8> {
        let mut out = [varint(0), varint(20_000), varint(0), vec![b'a'; 20_000]].concat();
        for _ in 0..times {
            out.extend([varint(20_000), varint(0), varint(0)].concat());
        }
        out.extend([0; 4]);
        out.extend(1u32.to_le_bytes());
        out
    }

    #[test]
    fn arquivo_pequeno_nao_pede_memoria_nem_trabalho_sem_fim() {
        let mut keys = 0;
        walk(&greedy(100_000), |_, _| keys += 1).unwrap();
        assert_eq!(keys, 100_001);

        // Um índice que aponta mil vezes pro mesmo bloco de 1 MB.
        let mut data = vec![0; 1024 * 1024];
        data.push(0);
        data.extend(crc([&data[..1024 * 1024], &[0]]).to_le_bytes());
        let handle = [varint(0), varint(1024 * 1024)].concat();
        let index = block(&vec![(b"z".to_vec(), handle); 1000]);
        let at = [
            varint(0),
            varint(0),
            varint(data.len()),
            varint(index.len()),
        ]
        .concat();
        data.extend(&index);
        data.push(0);
        data.extend(crc([&index, &[0]]).to_le_bytes());
        data.extend([at.clone(), vec![0; 40 - at.len()]].concat());
        data.extend(MAGIC.to_le_bytes());
        let mut found = Reader {
            work: 4 * 1024 * 1024,
            ..Reader::default()
        };
        found.table(&data);
        assert!(found.damaged && found.work == 0);

        // Itens demais, e um valor enorme.
        let names: Vec<_> = (0..200).map(|n| format!("jambo.{n}")).collect();
        let writes: Vec<_> = names
            .iter()
            .map(|n| (n.as_str(), Some(latin("x"))))
            .collect();
        let mut found = Reader::default();
        found.batch(&batch(1, &writes));
        assert!(found.damaged && found.newest.len() == MAX_ITEMS);
        let mut found = Reader::default();
        found.batch(&batch(1, &[("jambo.a", Some(vec![1; MAX_VALUE + 1]))]));
        assert!(found.damaged && found.newest.is_empty());
    }

    #[test]
    fn o_numero_da_gravacao_nao_estoura() {
        let two = [("jambo.a", Some(latin("x"))), ("jambo.b", None)];
        let mut found = Reader::default();
        found.batch(&batch(u64::MAX, &two));
        assert!(found.damaged && found.newest.len() == 1);
    }

    #[test]
    fn sem_a_versao_antiga_nao_ha_o_que_trazer() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_items(dir.path()).unwrap(), (Items::new(), false));
    }

    #[test]
    fn reconhece_o_aparelho_pelo_sal() {
        let mic = r"{0.0.1.00000000}.{aaaa}";
        let device = |id: &str| Device {
            id: id.into(),
            name: id.into(),
        };
        let devices = Devices {
            mics: vec![device("outro"), device(mic)],
            speakers: vec![device("caixa")],
            ..Devices::default()
        };
        let salt = "0123456789ABCDEF0123456789ABCDEF";
        let old = scramble("http://tauri.localhost", mic, salt);
        assert_eq!(old.len(), 64);

        let dir = tempfile::tempdir().unwrap();
        let row = [
            b"lixo http://tauri.localhost/",
            &[0; 8][..],
            salt.as_bytes(),
        ]
        .concat();
        fs::write(dir.path().join("MediaDeviceSalts"), row).unwrap();
        let gone = Some("0000".to_owned());
        let default = Some("default".to_owned());
        let chosen = OldDevices::new(dir.path(), Some(old.clone()), default.clone(), None);
        let found = chosen.unwrap().find(&devices.clone().into());
        assert_eq!((found.mic.as_deref(), found.lost), (Some(mic), false));
        let chosen = OldDevices::new(dir.path(), Some(old.clone()), None, gone);
        let found = chosen.unwrap().find(&devices.clone().into());
        assert_eq!((found.speaker, found.lost), (None, true));

        // Uma lista que falhou ou veio vazia não gasta a escolha daquele tipo.
        let gone = Some("0000".to_owned());
        let mut chosen = OldDevices::new(dir.path(), Some(old.clone()), None, gone).unwrap();
        let partial = Listed {
            speakers: Some(vec![device("caixa")]),
            ..Listed::default()
        };
        let found = chosen.find(&partial);
        assert!(found.lost && found.mic.is_none() && !chosen.is_spent());
        assert!(!chosen.find(&Devices::default().into()).lost && !chosen.is_spent());
        let found = chosen.find(&devices.clone().into());
        assert_eq!((found.mic.as_deref(), found.lost), (Some(mic), false));
        assert!(chosen.is_spent());

        // O sal geral, no arquivo de preferências.
        let dir = tempfile::tempdir().unwrap();
        let prefs = format!(r#"{{"media":{{"device_id_salt":"{salt}"}}}}"#);
        fs::write(dir.path().join("Preferences"), prefs).unwrap();
        let chosen = OldDevices::new(dir.path(), Some(old), None, None);
        assert_eq!(
            chosen.unwrap().find(&devices.clone().into()).mic.as_deref(),
            Some(mic)
        );
        assert_eq!(OldDevices::new(dir.path(), default, None, None), None);
    }
}
