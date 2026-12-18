//! AMD Neural externo (V4.26): a suite AMDNR by 3zwr1 (fork do OptiScaler)
//! como componente OPCIONAL baixado da release oficial do autor, nunca
//! embutido no zip nem no repo do BIGBIG. O launcher só: (1) baixa os tres
//! assets pinados por SHA-256 quando o jogador clica na aba AMD, para
//! `<home>\amdnr\`; (2) a cada Play reconcilia o proxy em `bin\` conforme o
//! interruptor `amd_neural` (liga: `OptiScaler.dll` da suite como
//! `bin\winmm.dll` + `bin\OptiScaler.ini` gerado do template da suite +
//! manifesto `bin\amdneural-installed.txt` com SHA-256 por arquivo; desliga:
//! remove so o que esta inalterado pelo manifesto). Arquivo estranho no
//! lugar, manifesto do OptiScaler (Mods) presente ou suite ausente:
//! recusa sem sobrescrever, avisa e o jogo abre sem proxy. Falha no meio
//! desfaz o que foi colocado: nunca proxy pela metade.
//!
//! V4.27 (paridade Jaxe, reimplementada): `WorkingScale` como fracao
//! (1.0/0.85/0.67), companions e arvores `OptiScaler\`, `dlssnr-amd\` e
//! `FSR4Fast\` sincronizados ao lado do proxy de forma incremental
//! (so o que falta ou mudou; pesos gerados e arquivos estranhos ficam),
//! runtime separado do interruptor da suite (off/auto/mochi), FG
//! 2x-6x e FSR-FG 2x sincronizados, ini minimo seguro (spoofing off,
//! menu Home, log off, inputs por modo), status por pacote com pesos
//! detectados, download/reinstall por pacote e o botao de abrir o
//! launcher do autor so no clique do jogador, com o SHA reconferido.
//!
//! Os pesos da rede neural NAO vem na suite: sao gerados localmente pelo
//! launcher do autor a partir do `nvngx_dlssnr.dll` do proprio usuario.
//! O BIGBIG nao fornece esse arquivo. O launcher do autor e guardado em
//! `amdnr\` e nunca executado por nos: so o clique do jogador o abre,
//! depois de o hash pinado ser reconferido. Licencas: AMDNR GPL-3.0 com credito
//! "AMDNR by 3zwr1" (ver NOTICE), OptiScaler GPL-3.0, componentes Intel
//! XeSS sob a licenca da Intel que acompanha a suite; o antivirus pode
//! perguntar sobre o proxy `winmm.dll` (padrao de DLL ao lado do exe).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::services::Progress;

/// Versao pinada da suite (release Alpha0.3.5.8.32 do autor).
pub const SUITE_VERSION: &str = "0.3.5.8.32";
/// Versao pinada do launcher do autor (guardado, nunca executado por nos).
pub const AUTHOR_LAUNCHER_VERSION: &str = "0.3.5.144";
/// Pagina oficial da release pinada.
pub const PAGE: &str =
    "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/tag/Alpha0.3.5.8.32";

/// Um asset oficial da release: nome, URL, tamanho e SHA-256 do digest
/// oficial da API do GitHub (conferidos na instalacao do Diego).
pub struct Asset {
    /// `suite` | `mochi` | `launcher`: the per-package download button.
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha: &'static str,
    /// Zip para extrair em `amdnr\` (o exe do autor fica guardado como esta).
    pub extract: bool,
}

pub const ASSETS: [Asset; 3] = [
    Asset {
        id: "suite",
        name: "AMDNR-v0.3.5.8.32.zip",
        url: "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/AMDNR-v0.3.5.8.32.zip",
        bytes: 451_275_821,
        sha: "007CDF3CE4054096EC39B918C8A1EBD6C798757D0F5EBEB74FF8D55D621A5B6F",
        extract: true,
    },
    Asset {
        id: "mochi",
        name: "AMDNR-Mochi-0.1.1-component.zip",
        url: "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/AMDNR-Mochi-0.1.1-component.zip",
        bytes: 126_760_892,
        sha: "60649599EA2CF897E217B961668D3C129A54A87D6688CE14EE1952C9143E04AE",
        extract: true,
    },
    Asset {
        id: "launcher",
        name: "AMDNR-Launcher-0.3.5.144.exe",
        url: "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/AMDNR-Launcher-0.3.5.144.exe",
        bytes: 79_412_144,
        sha: "E60B09A58F1F7AE928FF417AF00E93EC4C447807AB82025EA3C8C973C512AE96",
        extract: false,
    },
];

/// Tamanho total do download (para o texto do botao/dialogo).
pub const TOTAL_BYTES: u64 = 451_275_821 + 126_760_892 + 79_412_144;

/// Marcador de versao dentro de `amdnr\`, escrito pelo download da aba AMD.
const MARKER: &str = "bigbig-amdneural.txt";
/// Manifesto do staging em `bin\`.
pub const MANIFEST: &str = "amdneural-installed.txt";

/// Os nomes que o staging pode colocar em `bin\`: o proxy, o ini gerado,
/// os dois companions e as arvores da suite ao lado do proxy (V4.27).
/// Um caminho fora daqui lido do manifesto e descartado, para manifesto
/// alterado nunca apagar outra coisa.
pub const STAGED_FILES: [&str; 4] = [
    "winmm.dll",
    "OptiScaler.ini",
    "AMDNRFinalImageFlow.dll",
    "MochizukiNrRuntime.dll",
];

/// As arvores sincronizadas para `bin\` (relativas a `amdnr\` e a `bin\`).
pub const STAGED_TREES: [&str; 3] = ["OptiScaler", "dlssnr-amd", "FSR4Fast"];

/// Um caminho relativo do manifesto e nosso? Sem `..`, sem absoluto, e
/// dentro do conjunto staged (arquivo solto ou arvore).
pub fn staged_rel_ok(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    if rel.is_empty() || rel.starts_with('/') || rel.contains(':') {
        return false;
    }
    if rel.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return false;
    }
    STAGED_FILES.iter().any(|n| n.eq_ignore_ascii_case(&rel))
        || STAGED_TREES
            .iter()
            .any(|t| rel.len() > t.len() + 1 && rel[..t.len()].eq_ignore_ascii_case(t) && rel.as_bytes()[t.len()] == b'/')
}

/// A pasta da suite: `<home>\amdnr\`.
pub fn suite_dir(home: &Path) -> PathBuf {
    home.join("amdnr")
}

/// O que a aba AMD mostra da suite.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// `OptiScaler.dll` + `OptiScaler.ini` da suite presentes em `amdnr\`.
    pub present: bool,
    /// Versao do marcador (download feito pela aba AMD); `None` quando a
    /// suite foi colocada a mao, sem marcador nosso.
    pub version: Option<String>,
    /// Runtime Mochi presente (`MochizukiNrRuntime.dll`).
    pub mochi: bool,
    /// Launcher do autor presente (guardado, nunca executado por nos).
    pub author_launcher: bool,
    /// Pesos da rede detectados (gerados pelo programa do autor).
    pub weights: bool,
    /// XeSS completo em `bin\xess\` (so em [`status_bin`]).
    pub xess: bool,
    /// Proxy staged agora (manifesto + `winmm.dll` em `bin\`).
    pub staged: bool,
}

pub fn status(home: &Path) -> Status {
    let dir = suite_dir(home);
    let present = dir.join("OptiScaler.dll").is_file() && dir.join("OptiScaler.ini").is_file();
    let version = std::fs::read_to_string(dir.join(MARKER)).ok().and_then(|text| {
        text.lines().find_map(|line| {
            line.split_once('=')
                .filter(|(k, _)| k.trim() == "version")
                .map(|(_, v)| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
    });
    Status {
        present,
        version,
        mochi: dir.join("MochizukiNrRuntime.dll").is_file(),
        author_launcher: dir.join(ASSETS[2].name).is_file(),
        weights: weights_present_cached(home, None),
        xess: false,
        staged: false,
    }
}

/// O status completo da aba AMD: suite, pesos, XeSS e proxy staged.
pub fn status_bin(home: &Path, bin: &Path) -> Status {
    let mut st = status(home);
    st.weights = weights_present_cached(home, Some(bin));
    st.xess = ["libxess.dll", "libxess_fg.dll", "libxell.dll"]
        .iter()
        .all(|n| bin.join("xess").join(n).is_file());
    st.staged = is_staged(bin);
    st
}

/// O proxy nosso esta staged em `bin\` (manifesto presente e o
/// `winmm.dll` que ele nomeia no lugar)? E a verdade que gateia a
/// variavel do multiplicador: staging recusado, sem multiplicador.
pub fn is_staged(bin: &Path) -> bool {
    bin.join("winmm.dll").is_file() && Manifest::load(bin).has("winmm.dll")
}

/// O caminho do launcher do autor guardado em `amdnr\`.
pub fn author_launcher_path(home: &Path) -> PathBuf {
    suite_dir(home).join(ASSETS[2].name)
}

/// O launcher do autor guardado e exatamente o arquivo pinado
/// (tamanho + SHA-256)? Conferido de novo antes de o clique do
/// jogador poder abri-lo; nos nunca o executamos.
pub fn verify_author_launcher(home: &Path) -> bool {
    asset_ok(&author_launcher_path(home), &ASSETS[2])
}

/// Pesos gerados dentro de uma pasta (criterio do Jaxe, reimplementado):
/// os nomes conhecidos, ou um `*.bin` irmao de um `*.bin.sha256` (a suite
/// traz so os deltas; o `.bin` ao lado e o peso gerado neste PC).
fn weights_in(dir: &Path, depth: u32) -> bool {
    const KNOWN: [&str; 6] = [
        "LmxxfNrRuntime.pak",
        "dlssnr_on_amd_weights.bin",
        "neuralhub_host.dll",
        "CC_SMALL_FP8.bin",
        "CC_SILVER_AARDWOLD.bin",
        "dlssnr_weights.bin",
    ];
    if KNOWN.iter().any(|n| dir.join(n).is_file()) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if path.is_file() {
            if name.starts_with("dlssnr") && name.ends_with(".bin") {
                return true;
            }
            if let Some(stem) = name.strip_suffix(".bin.sha256")
                && dir.join(format!("{stem}.bin")).is_file()
            {
                return true;
            }
        } else if depth > 0 && path.is_dir() && weights_in(&path, depth - 1) {
            return true;
        }
    }
    false
}

/// Pesos detectados em `amdnr\` (e em `bin\`, onde o staging os coloca
/// ao lado do proxy). Sem pesos o neural e inerte: a aba e o Play dizem.
pub fn weights_present(home: &Path, bin: Option<&Path>) -> bool {
    weights_in(&suite_dir(home), 2)
        || bin.is_some_and(|b| weights_in(b, 2))
}

/// [`weights_present`] com cache de 5 s: a aba AMD le o status a cada
/// quadro e a arvore da suite tem milhares de arquivos.
pub fn weights_present_cached(home: &Path, bin: Option<&Path>) -> bool {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<Option<(std::time::Instant, PathBuf, bool)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some((at, dir, found)) = &*guard
        && *dir == home
        && at.elapsed() < std::time::Duration::from_secs(5)
    {
        return *found;
    }
    let found = weights_present(home, bin);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((std::time::Instant::now(), home.to_owned(), found));
    }
    found
}

fn sha_of(path: &Path) -> Option<String> {
    path.is_file().then(|| clancy_net::sha256_file(path).ok()).flatten()
}

fn asset_ok(path: &Path, asset: &Asset) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == asset.bytes)
        && sha_of(path).as_deref() == Some(asset.sha)
}

/// Baixa a suite pinada para `<home>\amdnr\` (so pelo botao da aba AMD,
/// nunca no Play, nunca silencioso): cada asset conferido por tamanho e
/// SHA-256 antes de extrair; asset ja presente e conferido nao baixa de
/// novo. Falha em qualquer asset para tudo com o motivo (nada e extraido
/// de asset nao conferido). O exe do autor fica guardado, nunca executado.
pub fn download(home: &Path, progress: &Progress) -> Result<Vec<String>> {
    download_packages(home, progress, &["suite", "mochi", "launcher"])
}

/// Baixa/reinstala so os pacotes pedidos (`suite`/`mochi`/`launcher`,
/// V4.27: um botao por pacote na aba AMD). Asset ja presente e
/// conferido nao baixa de novo, mas re-extrai (reinstall de verdade,
/// sem apagar pesos gerados: a extracao e por cima). O marcador so e
/// escrito com a suite presente.
pub fn download_packages(home: &Path, progress: &Progress, which: &[&str]) -> Result<Vec<String>> {
    let say = |s: String| {
        if let Ok(mut p) = progress.lock() {
            *p = s;
        }
    };
    let dir = suite_dir(home);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut lines = Vec::new();
    let wanted: Vec<&Asset> = ASSETS.iter().filter(|a| which.contains(&a.id)).collect();
    if wanted.is_empty() {
        bail!("no AMDNR package asked for");
    }
    for asset in &wanted {
        let to = dir.join(asset.name);
        if asset_ok(&to, asset) {
            lines.push(format!("AMDNR: {} already in {} (SHA-256 checked)", asset.name, dir.display()));
            continue;
        }
        // Baixa para `.part` e so promove conferido: um download cortado
        // nunca ocupa o nome final parecendo completo.
        let part = dir.join(format!("{}.part", asset.name));
        let _ = std::fs::remove_file(&part);
        let name = asset.name;
        clancy_net::download(asset.url, &part, |done, total| {
            say(match total {
                Some(t) if t > 0 => format!("{name}: {} / {} MB", done >> 20, (t >> 20).max(1)),
                _ => format!("{name}: {} MB", done >> 20),
            })
        })
        .with_context(|| format!("download of {}", asset.url))?;
        if !asset_ok(&part, asset) {
            let got = sha_of(&part).unwrap_or_else(|| "unreadable".into());
            let len = std::fs::metadata(&part).map_or(0, |m| m.len());
            let _ = std::fs::remove_file(&part);
            bail!(
                "{} is not the pinned file (SHA-256 {got}, {len} bytes, expected {} / {}); not installed",
                asset.url,
                asset.sha,
                asset.bytes
            );
        }
        std::fs::rename(&part, &to)
            .with_context(|| format!("putting {} in place", to.display()))?;
        lines.push(format!("AMDNR: {} downloaded (SHA-256 checked)", asset.name));
    }
    for asset in wanted.iter().filter(|a| a.extract) {
        say(format!("AMDNR: extracting {}", asset.name));
        clancy_net::unzip(&dir.join(asset.name), &dir, &[])
            .with_context(|| format!("extracting {}", asset.name))?;
        lines.push(format!("AMDNR: {} extracted into {}", asset.name, dir.display()));
    }
    let marker = format!(
        "# Written by the BIGBIG launcher: the external AMDNR suite (AMDNR by 3zwr1)\r\n\
         # downloaded from the author's official release at the player's click (AMD tab).\r\n\
         # BIGBIG does not ship it. Neural weights are not included: they are generated\r\n\
         # locally by the author's launcher from the player's own nvngx_dlssnr.dll.\r\n\
         version = {SUITE_VERSION}\r\n\
         author_launcher = {AUTHOR_LAUNCHER_VERSION}\r\n\
         page = {PAGE}\r\n"
    );
    if status(home).present {
        std::fs::write(dir.join(MARKER), marker)?;
        lines.push(format!(
            "AMDNR {SUITE_VERSION}: suite ready in {} (external, by 3zwr1; weights not included)",
            dir.display()
        ));
    } else if which.contains(&"suite") {
        bail!("AMDNR suite extracted but OptiScaler.dll/OptiScaler.ini are not in {}", dir.display());
    }
    Ok(lines)
}

/// O manifesto do staging: versao da suite + cada arquivo com seu SHA-256.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub version: Option<String>,
    /// (caminho relativo em bin, sha256, tamanho se conhecido)
    pub files: Vec<(String, String, Option<u64>)>,
}

impl Manifest {
    pub fn parse(text: &str) -> Manifest {
        let mut m = Manifest::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "version" if !value.is_empty() => m.version = Some(value.to_owned()),
                "file" => {
                    // `file = <sha> [<tamanho>] <caminho relativo>`; o
                    // formato da V4.26 (sem tamanho) continua lido.
                    let mut p = value.splitn(2, ' ');
                    let (Some(sha), Some(rest)) = (p.next(), p.next()) else { continue };
                    let rest = rest.trim();
                    let (size, name) = match rest.split_once(' ') {
                        Some((n, name)) if n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty() => {
                            (n.parse::<u64>().ok(), name.trim())
                        }
                        _ => (None, rest),
                    };
                    if sha.len() == 64
                        && sha.bytes().all(|b| b.is_ascii_hexdigit())
                        && staged_rel_ok(name)
                    {
                        m.files.push((name.replace('\\', "/"), sha.to_ascii_uppercase(), size));
                    }
                }
                _ => {}
            }
        }
        m
    }

    pub fn text(&self) -> String {
        let mut out = String::from(
            "# Written by the BIGBIG launcher: the external AMDNR suite (AMDNR by 3zwr1)\r\n\
             # staged in this folder while the AMD Neural switch is on. Turning it off\r\n\
             # removes these files where they are unchanged. BIGBIG does not ship them.\r\n",
        );
        if let Some(v) = &self.version {
            out.push_str(&format!("version = {v}\r\n"));
        }
        for (name, sha, size) in &self.files {
            match size {
                Some(n) => out.push_str(&format!("file = {sha} {n} {name}\r\n")),
                None => out.push_str(&format!("file = {sha} {name}\r\n")),
            }
        }
        out
    }

    pub fn load(bin: &Path) -> Manifest {
        std::fs::read_to_string(bin.join(MANIFEST)).map(|t| Manifest::parse(&t)).unwrap_or_default()
    }

    fn has(&self, name: &str) -> bool {
        self.files.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(name))
    }

    fn entry(&self, name: &str) -> Option<&(String, String, Option<u64>)> {
        self.files.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name))
    }

    fn save(&self, bin: &Path) -> std::io::Result<()> {
        let path = bin.join(MANIFEST);
        if self.files.is_empty() && self.version.is_none() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        std::fs::write(path, self.text())
    }
}

/// O multiplicador XeFG pedido pelo picker `amd_neural_fg`
/// (`off|2x|3x|4x|5x|6x`; `fsr2x` nao e XeFG).
pub fn fg_factor(choice: &str) -> Option<u32> {
    match choice.trim().to_ascii_lowercase().as_str() {
        "2x" => Some(2),
        "3x" => Some(3),
        "4x" => Some(4),
        "5x" => Some(5),
        "6x" => Some(6),
        _ => None,
    }
}

/// O modo de quadros gerados da suite, sincronizado com o picker
/// principal (quem vence e este, nomeado na tela).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FgMode {
    Off,
    /// XeFG 2x-6x pelo proxy (o motor pede, o proxy destrava).
    Xe(u32),
    /// FSR-FG 2x pela suite.
    Fsr2,
}

pub fn fg_mode(choice: &str) -> FgMode {
    if choice.trim().eq_ignore_ascii_case("fsr2x") {
        FgMode::Fsr2
    } else if let Some(n) = fg_factor(choice) {
        FgMode::Xe(n)
    } else {
        FgMode::Off
    }
}

/// (passes, escala como FRACAO do quadro, placement, RunBeforeSR) do
/// preset: quality 3 passes depois do upscale em 1.0, balanced 2 antes
/// em 0.85, lowlatency 1 antes em 0.67. A V4.26 escrevia 100/85/67,
/// unidade errada para a chave (fracao, diz o texto da suite).
pub fn preset_passes(preset: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match preset.trim().to_ascii_lowercase().as_str() {
        "balanced" => ("2", "0.85", "pre", "true"),
        "lowlatency" => ("1", "0.67", "pre", "true"),
        _ => ("3", "1.0", "post", "false"),
    }
}

/// O que o ini gerado precisa saber, separado por peca (V4.27): suite
/// ligada nao forca neural, e FG nao forca runtime.
#[derive(Clone, Debug)]
pub struct NrConfig {
    /// `off` (so FG) | `auto` (a suite escolhe) | `mochi`.
    pub runtime: String,
    pub fg: FgMode,
    pub preset: String,
    /// Passes custom por cima do preset (`preset` = o do preset).
    pub passes: String,
    /// Escala custom como fracao (`preset` = a do preset).
    pub scale: String,
    /// Dynamic MFG da suite (so no modo XeFG): o multiplicador varia
    /// para mirar um alvo de quadros em vez de ficar fixo.
    pub dynamic_mfg: bool,
    /// Alvo do Dynamic MFG: `auto` (a suite escolhe, nada escrito) ou
    /// 60/90/120/144/165/180/240.
    pub mfg_target: String,
    /// O upscaler do motor e FSR (senao XeSS) para `[Upscalers]`.
    pub upscaler_fsr: bool,
}

impl NrConfig {
    pub fn runtime_on(&self) -> bool {
        !self.runtime.trim().eq_ignore_ascii_case("off")
    }
    /// O rotulo curto do F9 (`CLANCY_NR_SHOWN`).
    pub fn shown_label(&self) -> String {
        let runtime = if self.runtime_on() {
            self.runtime.trim().to_ascii_uppercase()
        } else {
            "FG".to_owned()
        };
        match self.fg {
            FgMode::Xe(n) => format!("{runtime} X{n}"),
            FgMode::Fsr2 => format!("{runtime} FSR2X"),
            FgMode::Off => runtime,
        }
    }
}

/// O `bin\OptiScaler.ini` gerado: o template da suite com as chaves
/// reais ajustadas (conferidas no ini da 0.3.5.8.32). Minimo seguro:
/// spoofing off, menu em Home (Insert colide com o mod menu), log off,
/// inputs por modo, Dynamic MFG conforme a escolha (so no modo
/// XeFG da suite; fora dele sempre off e sem alvo), FSR4Fast off
/// (forcado off no RDNA4 pela propria suite) e `[Libraries]` para as
/// arvores staged em `bin\OptiScaler\`.
pub fn ini_text(template: &str, bin: &Path, cfg: &NrConfig) -> String {
    let lib = |name: &str| bin.join("OptiScaler").join(name).display().to_string();
    let (preset_passes_n, preset_scale, placement, run_before) = preset_passes(&cfg.preset);
    let passes = match cfg.passes.trim() {
        "1" | "2" | "3" => cfg.passes.trim(),
        _ => preset_passes_n,
    };
    let scale = match cfg.scale.trim() {
        "1.0" | "0.85" | "0.75" | "0.67" | "0.50" => cfg.scale.trim(),
        _ => preset_scale,
    };
    let runtime_on = cfg.runtime_on();
    let backend = if cfg.runtime.trim().eq_ignore_ascii_case("auto") {
        "auto"
    } else {
        "mochizuki"
    };
    // Inputs por modo: FG XeFG fecha tudo e so o Ffx fica se o neural
    // roda; sem FG, XeSS+Ffx alimentam o neural; DLSS/FSR2/FSR3 sempre
    // off (este titulo nao os chama por aqui).
    let (ffx_inputs, xess_inputs) = match cfg.fg {
        FgMode::Xe(_) => (runtime_on, false),
        FgMode::Fsr2 => (true, false),
        FgMode::Off => (runtime_on, runtime_on),
    };
    let bool_s = |b: bool| if b { "true" } else { "false" }.to_owned();
    let mut keys: Vec<(&str, &str, String)> = vec![
        ("Upscalers", "Dx12Upscaler", if cfg.upscaler_fsr { "ffx" } else { "xess" }.into()),
        ("Spoofing", "Dxgi", "false".into()),
        ("Spoofing", "StreamlineSpoofing", "false".into()),
        ("Spoofing", "VulkanExtensionSpoofing", "false".into()),
        ("Menu", "ShortcutKey", "0x24".into()),
        ("Log", "LogToFile", "false".into()),
        ("DlssNr", "Enabled", bool_s(runtime_on)),
        ("DlssNr", "NrBackend", backend.into()),
        ("DlssNr", "Passes", passes.into()),
        ("DlssNr", "WorkingScale", scale.into()),
        ("DlssNr", "AmdPlacement", placement.into()),
        ("DlssNr", "RunBeforeSR", run_before.into()),
        ("DlssNr", "AmdFinalImage", "false".into()),
        ("DlssNr", "SkinProtection", "true".into()),
        ("DlssNr", "AmdFaceDetail", "true".into()),
        ("DlssNr", "AmdTemporalStability", "0.65".into()),
        ("DlssNr", "Intensity", "auto".into()),
        ("DlssNr", "Style", "auto".into()),
        ("DlssNr", "AmdNeuralLighting", "auto".into()),
        ("DLSS", "NeuralHubEnabled", "false".into()),
        ("DLSS", "NeuralHubNrEnabled", "false".into()),
        ("FSR", "Fsr4FastShaders", "off".into()),
        ("AmdRtgi", "Enabled", "false".into()),
        ("AmdGi", "Enabled", "false".into()),
        ("AmdLook", "Enabled", "false".into()),
        ("Inputs", "EnableDlssInputs", "false".into()),
        ("Inputs", "EnableFsr2Inputs", "false".into()),
        ("Inputs", "EnableFsr3Inputs", "false".into()),
        ("Inputs", "UseFsr2Inputs", "false".into()),
        ("Inputs", "UseFsr3Inputs", "false".into()),
        ("Inputs", "EnableFfxInputs", bool_s(ffx_inputs)),
        ("Inputs", "UseFfxInputs", bool_s(ffx_inputs)),
        ("Inputs", "EnableXeSSInputs", bool_s(xess_inputs)),
        ("Libraries", "XeFGPath", lib("libxess_fg.dll")),
        ("Libraries", "XeLLPath", lib("libxell.dll")),
        ("Libraries", "XeSSPath", lib("libxess.dll")),
        ("Libraries", "FfxDx12SRPath", lib("amd_fidelityfx_upscaler_dx12.dll")),
        ("Libraries", "FfxDx12FGPath", lib("amd_fidelityfx_framegeneration_dx12.dll")),
        ("Libraries", "FfxDx12Path", lib("amd_fidelityfx_loader_dx12.dll")),
        ("Libraries", "FfxDx12RRPath", lib("amd_fidelityfx_denoiser_dx12.dll")),
        ("Libraries", "FfxDx12RCPath", lib("amd_fidelityfx_radiancecache_dx12.dll")),
    ];
    match cfg.fg {
        FgMode::Xe(n) => {
            let interp = (n - 1).to_string();
            keys.extend([
                ("FrameGen", "Enabled", "true".into()),
                ("FrameGen", "FGInput", "xefg".into()),
                ("FrameGen", "FGOutput", "xefg".into()),
                ("FrameGen", "DisableHudless", "false".into()),
                ("FrameGen", "AllowXeFGWithNativeXeFG", "true".into()),
                ("XeFG", "InterpolationCount", interp.clone()),
                ("XeFG", "OverrideInterpolationCount", interp.clone()),
                ("XeFG", "MaxInterpolatedFrames", interp),
                ("XeFG", "UnlockMFG", "true".into()),
                ("XeFG", "IgnoreInitChecks", "true".into()),
                ("XeFG", "AllowOnThisGame", "true".into()),
                ("XeFG", "UIComposition", "auto".into()),
                ("XeFG", "DynamicMFG", bool_s(cfg.dynamic_mfg)),
            ]);
            // O alvo so e escrito com um valor escolhido; `auto`
            // deixa a suite decidir (a chave nem aparece).
            let target = cfg.mfg_target.trim();
            if cfg.dynamic_mfg
                && matches!(target, "60" | "90" | "120" | "144" | "165" | "180" | "240")
            {
                keys.push(("XeFG", "FramerateTargetDMFG", target.into()));
            }
        }
        FgMode::Fsr2 => {
            keys.extend([
                ("FrameGen", "Enabled", "true".into()),
                ("FrameGen", "FGInput", "xefg".into()),
                ("FrameGen", "FGOutput", "fsrfg".into()),
                ("FrameGen", "DisableHudless", "false".into()),
                ("XeFG", "UnlockMFG", "false".into()),
                ("XeFG", "DynamicMFG", "false".into()),
            ]);
        }
        FgMode::Off => {
            keys.push(("FrameGen", "Enabled", "false".into()));
            keys.push(("XeFG", "UnlockMFG", "false".into()));
            keys.push(("XeFG", "DynamicMFG", "false".into()));
        }
    }
    let refs: Vec<(&str, &str, &str)> =
        keys.iter().map(|(s, k, v)| (*s, *k, v.as_str())).collect();
    crate::optiscaler::set_keys(template, &refs)
}

/// Remove o que o manifesto nomeia e esta inalterado; alterado fica e e
/// nomeado. Pesos gerados e arquivos fora do manifesto nunca sao
/// tocados. Devolve os avisos (arquivos mantidos).
fn remove_staged(bin: &Path) -> Vec<String> {
    let m = Manifest::load(bin);
    let mut warnings = Vec::new();
    for (name, sha, size) in &m.files {
        let path = bin.join(name);
        let unchanged = match std::fs::metadata(&path) {
            Err(_) => continue,
            Ok(meta) if size.is_some_and(|n| n != meta.len()) => false,
            Ok(_) => sha_of(&path).as_deref() == Some(sha.as_str()),
        };
        if unchanged {
            if let Err(e) = std::fs::remove_file(&path) {
                warnings.push(format!("amdneural: {name} not removed ({e})"));
            }
        } else if path.exists() {
            warnings.push(format!(
                "amdneural: {name} changed since it was staged; left in {}",
                bin.display()
            ));
        }
    }
    // Pastas das arvores que ficaram vazias somem; com peso/log dentro, ficam.
    for tree in STAGED_TREES {
        prune_empty_dirs(&bin.join(tree));
    }
    let _ = std::fs::remove_file(bin.join(MANIFEST));
    warnings
}

fn prune_empty_dirs(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                prune_empty_dirs(&entry.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// O resultado do reconcile: avisos e se o proxy ficou staged de
/// verdade (so entao o Play emite multiplicador/uncapped).
#[derive(Clone, Debug, Default)]
pub struct Reconcile {
    pub warnings: Vec<String>,
    pub staged: bool,
}

/// Reconcilia o proxy em `bin\` com o interruptor, a cada Play (depois dos
/// inis do titulo, antes do spawn). Nunca bloqueia o Play: devolve avisos
/// e em qualquer falha o jogo abre sem proxy, sem nada pela metade.
pub fn reconcile(home: &Path, bin: &Path, on: bool, cfg: &NrConfig) -> Reconcile {
    if !on {
        return Reconcile { warnings: remove_staged(bin), staged: false };
    }
    let suite = suite_dir(home);
    if !status(home).present {
        let mut warnings = remove_staged(bin);
        warnings.push(format!(
            "amdneural: suite not in {} (download it on the AMD tab); playing without the proxy",
            suite.display()
        ));
        return Reconcile { warnings, staged: false };
    }
    // Colisao com o OptiScaler/MFG Unlocker da pagina Mods: os nomes sao
    // os mesmos, um removeria o arquivo do outro. Recusa nomeando a saida.
    let other = crate::optiscaler::Manifest::load(bin);
    if other.optiscaler.is_some() || other.unlocker.is_some() || !other.files.is_empty() {
        return Reconcile {
            warnings: vec![
                "amdneural: OptiScaler/MFG Unlocker from the Mods page is installed in bin; \
                 AMD Neural refused (turn that off on the Mods page first); playing without the proxy"
                    .into(),
            ],
            staged: false,
        };
    }
    // Arquivo estranho no lugar (sem manifesto nosso e diferente do da
    // suite): nunca sobrescrever. Conferido antes de copiar qualquer
    // coisa, para a recusa nao tocar num staging bom anterior.
    let manifest = Manifest::load(bin);
    match foreign_files(&suite, bin, &manifest) {
        Ok(foreign) if !foreign.is_empty() => {
            return Reconcile {
                warnings: vec![format!(
                    "amdneural: {} in {} was not put there by the launcher; AMD Neural refused, \
                     nothing overwritten; playing without the proxy",
                    foreign.join(", "),
                    bin.display()
                )],
                staged: false,
            };
        }
        Ok(_) => {}
        Err(e) => {
            return Reconcile {
                warnings: vec![format!(
                    "amdneural: staging check failed ({e:#}); playing without the proxy"
                )],
                staged: false,
            };
        }
    }
    match stage(&suite, bin, cfg, &manifest) {
        Ok(()) => Reconcile { warnings: Vec::new(), staged: true },
        Err(e) => {
            let mut warnings = remove_staged(bin);
            warnings.push(format!("amdneural: staging failed ({e:#}); playing without the proxy"));
            Reconcile { warnings, staged: false }
        }
    }
}

/// Os arquivos (origem na suite, caminho relativo em bin) do staging:
/// proxy, companions e as tres arvores inteiras.
fn staged_sources(suite: &Path) -> Vec<(PathBuf, String)> {
    let mut out = vec![(suite.join("OptiScaler.dll"), "winmm.dll".to_owned())];
    for companion in ["AMDNRFinalImageFlow.dll", "MochizukiNrRuntime.dll"] {
        let from = suite.join(companion);
        if from.is_file() {
            out.push((from, companion.to_owned()));
        }
    }
    for tree in STAGED_TREES {
        collect_tree(&suite.join(tree), tree, &mut out);
    }
    out
}

fn collect_tree(dir: &Path, rel: &str, out: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let child = format!("{rel}/{name}");
        if path.is_dir() {
            collect_tree(&path, &child, out);
        } else if path.is_file() {
            out.push((path, child));
        }
    }
}

/// Arquivos no destino que nao sao nossos nem iguais aos da suite.
fn foreign_files(suite: &Path, bin: &Path, manifest: &Manifest) -> Result<Vec<String>> {
    let mut foreign = Vec::new();
    // O ini gerado: estranho se existe sem manifesto nosso.
    if bin.join("OptiScaler.ini").exists() && !manifest.has("OptiScaler.ini") {
        foreign.push("OptiScaler.ini".to_owned());
    }
    for (from, rel) in staged_sources(suite) {
        let to = bin.join(&rel);
        if !to.exists() || manifest.has(&rel) {
            continue;
        }
        let same_size = std::fs::metadata(&to).map(|m| m.len()).ok()
            == std::fs::metadata(&from).map(|m| m.len()).ok();
        if !(same_size && sha_of(&to) == sha_of(&from)) {
            foreign.push(rel);
            if foreign.len() >= 5 {
                break;
            }
        }
    }
    Ok(foreign)
}

/// Coloca proxy + ini + companions + arvores e o manifesto por ultimo.
/// Incremental: arquivo ja no lugar, do mesmo tamanho e nomeado no
/// manifesto, fica sem recopiar nem hashear (a arvore tem milhares de
/// arquivos); o que copia e conferido por SHA-256. Pesos gerados no
/// destino (fora das origens) nunca sao tocados.
fn stage(suite: &Path, bin: &Path, cfg: &NrConfig, manifest: &Manifest) -> Result<()> {
    std::fs::create_dir_all(bin)?;
    let template = std::fs::read_to_string(suite.join("OptiScaler.ini"))
        .context("reading the suite OptiScaler.ini template")?;
    let ini = ini_text(&template, bin, cfg);
    let mut placed: Vec<(String, String, Option<u64>)> = Vec::new();
    for (from, rel) in staged_sources(suite) {
        let to = bin.join(&rel);
        let src_len = std::fs::metadata(&from).map(|m| m.len()).unwrap_or(0);
        if let Some((_, sha, _)) = manifest.entry(&rel)
            && std::fs::metadata(&to).is_ok_and(|m| m.len() == src_len)
        {
            placed.push((rel, sha.clone(), Some(src_len)));
            continue;
        }
        if std::fs::metadata(&to).is_ok_and(|m| m.len() == src_len)
            && let Some(sha) = sha_of(&to)
            && sha_of(&from).as_deref() == Some(sha.as_str())
        {
            // Igual ao da suite e sem manifesto (colocado a mao): adota.
            placed.push((rel, sha, Some(src_len)));
            continue;
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&from, &to).with_context(|| format!("copying to {}", to.display()))?;
        let got = sha_of(&to).with_context(|| format!("hashing {}", to.display()))?;
        let want = sha_of(&from).with_context(|| format!("hashing {}", from.display()))?;
        if got != want {
            bail!("{} failed its SHA-256 check after copying", to.display());
        }
        placed.push((rel, got, Some(src_len)));
    }
    let ini_path = bin.join("OptiScaler.ini");
    std::fs::write(&ini_path, &ini).with_context(|| format!("writing {}", ini_path.display()))?;
    let ini_sha = sha_of(&ini_path).context("hashing the generated OptiScaler.ini")?;
    let ini_len = std::fs::metadata(&ini_path).map(|m| m.len()).ok();
    placed.push(("OptiScaler.ini".to_owned(), ini_sha, ini_len));
    let version = status(suite.parent().unwrap_or(suite))
        .version
        .unwrap_or_else(|| SUITE_VERSION.to_owned());
    Manifest { version: Some(version), files: placed }.save(bin)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clancy-launcher-amdneural-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn cfg(runtime: &str, fg: FgMode, preset: &str) -> NrConfig {
        NrConfig {
            runtime: runtime.into(),
            fg,
            preset: preset.into(),
            passes: "preset".into(),
            scale: "preset".into(),
            dynamic_mfg: false,
            mfg_target: "auto".into(),
            upscaler_fsr: true,
        }
    }

    /// Uma suite falsa minima em `<home>\amdnr\` + `bin\` vazio, com as
    /// tres arvores e um delta de peso sem o `.bin` irmao.
    fn fake_suite(home: &Path) -> PathBuf {
        let suite = suite_dir(home);
        std::fs::create_dir_all(suite.join("OptiScaler")).unwrap();
        std::fs::create_dir_all(suite.join("dlssnr-amd").join("models")).unwrap();
        std::fs::create_dir_all(suite.join("FSR4Fast")).unwrap();
        std::fs::write(suite.join("OptiScaler.dll"), b"proxy-bytes").unwrap();
        std::fs::write(
            suite.join("OptiScaler.ini"),
            "[Upscalers]\r\nDx12Upscaler = auto\r\n\r\n[FrameGen]\r\nEnabled = auto\r\nFGInput = auto\r\nFGOutput = auto\r\nDisableHudless = auto\r\n\r\n[XeFG]\r\nInterpolationCount = auto\r\nUnlockMFG = auto\r\nDynamicMFG = auto\r\n\r\n[DlssNr]\r\nNrBackend = auto\r\nEnabled = false\r\nPasses = auto\r\nWorkingScale = auto\r\nAmdPlacement = pre\r\nRunBeforeSR = auto\r\n\r\n[Inputs]\r\nEnableFfxInputs = auto\r\nUseFfxInputs = auto\r\nEnableXeSSInputs = auto\r\nEnableDlssInputs = auto\r\n\r\n[Libraries]\r\nXeFGPath = auto\r\nXeLLPath = auto\r\n\r\n[Spoofing]\r\nDxgi = auto\r\nStreamlineSpoofing = auto\r\n\r\n[Menu]\r\nShortcutKey = auto\r\n\r\n[Log]\r\nLogToFile = auto\r\n",
        )
        .unwrap();
        std::fs::write(suite.join("AMDNRFinalImageFlow.dll"), b"flow").unwrap();
        std::fs::write(suite.join("MochizukiNrRuntime.dll"), b"mochi").unwrap();
        std::fs::write(suite.join("OptiScaler").join("libxess_fg.dll"), b"xefg").unwrap();
        std::fs::write(suite.join("dlssnr-amd").join("models").join("net.bin.sha256"), b"delta").unwrap();
        std::fs::write(suite.join("FSR4Fast").join("fast.dll"), b"fast").unwrap();
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        bin
    }

    #[test]
    fn dynamic_mfg_ini_only_in_xefg_mode_with_chosen_target() {
        let home = scratch("dynamic-mfg");
        let bin = fake_suite(&home);
        let template = std::fs::read_to_string(suite_dir(&home).join("OptiScaler.ini")).unwrap();
        // On + alvo escolhido, modo XeFG: as duas chaves.
        let mut c = cfg("off", FgMode::Xe(4), "quality");
        c.dynamic_mfg = true;
        c.mfg_target = "165".into();
        let out = ini_text(&template, &bin, &c);
        assert!(out.contains("DynamicMFG=true"), "{out}");
        assert!(out.contains("FramerateTargetDMFG=165"), "{out}");
        // On + auto: liga sem escrever alvo.
        c.mfg_target = "auto".into();
        let out = ini_text(&template, &bin, &c);
        assert!(out.contains("DynamicMFG=true"), "{out}");
        assert!(!out.contains("FramerateTargetDMFG"), "{out}");
        // Alvo invalido nao e escrito.
        c.mfg_target = "999".into();
        let out = ini_text(&template, &bin, &c);
        assert!(!out.contains("FramerateTargetDMFG"), "{out}");
        // Off: false e sem alvo, mesmo com alvo escolhido.
        c.dynamic_mfg = false;
        c.mfg_target = "120".into();
        let out = ini_text(&template, &bin, &c);
        assert!(out.contains("DynamicMFG=false"), "{out}");
        assert!(!out.contains("FramerateTargetDMFG"), "{out}");
        // Fora do modo XeFG (FSR2 e Off): sempre false, sem alvo.
        for fg in [FgMode::Fsr2, FgMode::Off] {
            let mut c = cfg("off", fg, "quality");
            c.dynamic_mfg = true;
            c.mfg_target = "144".into();
            let out = ini_text(&template, &bin, &c);
            assert!(out.contains("DynamicMFG=false"), "{fg:?}: {out}");
            assert!(!out.contains("FramerateTargetDMFG"), "{fg:?}: {out}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn descriptors_are_the_pinned_official_assets() {
        assert_eq!(ASSETS.len(), 3);
        assert_eq!(ASSETS[0].bytes, 451_275_821);
        assert_eq!(ASSETS[1].bytes, 126_760_892);
        assert_eq!(ASSETS[2].bytes, 79_412_144);
        assert_eq!(ASSETS.iter().map(|a| a.id).collect::<Vec<_>>(), ["suite", "mochi", "launcher"]);
        for a in &ASSETS {
            assert!(a.url.starts_with(
                "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/"
            ));
            assert!(a.url.ends_with(a.name));
            assert_eq!(a.sha.len(), 64);
        }
        assert_eq!(fg_factor("off"), None);
        assert_eq!(fg_factor("2x"), Some(2));
        assert_eq!(fg_factor("6x"), Some(6));
        assert_eq!(fg_mode("fsr2x"), FgMode::Fsr2);
        assert_eq!(fg_mode("off"), FgMode::Off);
        // WorkingScale e fracao do quadro, nao percento.
        assert_eq!(preset_passes("quality"), ("3", "1.0", "post", "false"));
        assert_eq!(preset_passes("balanced"), ("2", "0.85", "pre", "true"));
        assert_eq!(preset_passes("lowlatency"), ("1", "0.67", "pre", "true"));
    }

    #[test]
    fn ini_uses_the_suites_real_keys_and_safe_minimum() {
        let home = scratch("ini");
        let bin = fake_suite(&home);
        let template = std::fs::read_to_string(suite_dir(&home).join("OptiScaler.ini")).unwrap();
        let out = ini_text(&template, &bin, &cfg("mochi", FgMode::Xe(4), "quality"));
        for want in [
            "Dx12Upscaler=ffx",
            "Dxgi=false",
            "StreamlineSpoofing=false",
            "ShortcutKey=0x24",
            "LogToFile=false",
            "FGInput=xefg",
            "FGOutput=xefg",
            "DisableHudless=false",
            "InterpolationCount=3",
            "OverrideInterpolationCount=3",
            "MaxInterpolatedFrames=3",
            "UnlockMFG=true",
            "DynamicMFG=false",
            "NrBackend=mochizuki",
            "Passes=3",
            "WorkingScale=1.0",
            "AmdPlacement=post",
            "RunBeforeSR=false",
            "EnableFfxInputs=true",
            "EnableXeSSInputs=false",
            "EnableDlssInputs=false",
        ] {
            assert!(out.contains(want), "missing {want} in:\n{out}");
        }
        assert!(out.contains("OptiScaler"), "{out}");
        assert!(out.contains("libxess_fg.dll"), "{out}");
        // FG sem neural: runtime off no ini, FG continua.
        let out = ini_text(&template, &bin, &cfg("off", FgMode::Xe(6), "balanced"));
        assert!(out.contains("[DlssNr]"), "{out}");
        assert!(out.contains("Enabled=false"), "{out}");
        assert!(out.contains("InterpolationCount=5"), "{out}");
        assert!(out.contains("EnableFfxInputs=false"), "{out}");
        // Neural sem FG + custom passes/escala por cima do preset.
        let mut c = cfg("auto", FgMode::Off, "lowlatency");
        c.passes = "2".into();
        c.scale = "0.75".into();
        let out = ini_text(&template, &bin, &c);
        assert!(out.contains("[FrameGen]\r\nEnabled=false"), "{out}");
        assert!(out.contains("NrBackend=auto"), "{out}");
        assert!(out.contains("Passes=2") && out.contains("WorkingScale=0.75"), "{out}");
        assert!(out.contains("EnableXeSSInputs=true"), "{out}");
        // FSR-FG 2x pela suite.
        let out = ini_text(&template, &bin, &cfg("mochi", FgMode::Fsr2, "balanced"));
        assert!(out.contains("FGOutput=fsrfg"), "{out}");
        assert!(out.contains("WorkingScale=0.85"), "{out}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn on_stages_trees_incrementally_off_removes_unchanged_keeps_weights() {
        let home = scratch("onoff");
        let bin = fake_suite(&home);
        assert!(status(&home).present);
        assert!(!weights_present(&home, Some(&bin)), "delta sem .bin nao e peso");
        let rec = reconcile(&home, &bin, true, &cfg("mochi", FgMode::Xe(4), "quality"));
        assert!(rec.staged && rec.warnings.is_empty(), "{rec:?}");
        assert!(is_staged(&bin));
        assert_eq!(std::fs::read(bin.join("winmm.dll")).unwrap(), b"proxy-bytes");
        assert!(bin.join("OptiScaler").join("libxess_fg.dll").is_file());
        assert!(bin.join("dlssnr-amd").join("models").join("net.bin.sha256").is_file());
        assert!(bin.join("FSR4Fast").join("fast.dll").is_file());
        let m = Manifest::load(&bin);
        assert!(m.files.len() >= 7, "{:?}", m.files);
        for (name, sha, _) in &m.files {
            assert_eq!(sha_of(&bin.join(name)).as_deref(), Some(sha.as_str()), "{name}");
        }
        // Peso gerado ao lado do delta: detectado e preservado.
        std::fs::write(bin.join("dlssnr-amd").join("models").join("net.bin"), b"weights").unwrap();
        assert!(weights_present(&home, Some(&bin)));
        // Ligar de novo: incremental, sem estranho, ini novo.
        let rec = reconcile(&home, &bin, true, &cfg("mochi", FgMode::Xe(6), "balanced"));
        assert!(rec.staged && rec.warnings.is_empty(), "{rec:?}");
        assert!(std::fs::read_to_string(bin.join("OptiScaler.ini")).unwrap().contains("InterpolationCount=5"));
        // Desligar: some o nosso inalterado, o peso gerado fica.
        let rec = reconcile(&home, &bin, false, &cfg("mochi", FgMode::Off, "quality"));
        assert!(!rec.staged && rec.warnings.is_empty(), "{rec:?}");
        for name in STAGED_FILES {
            assert!(!bin.join(name).exists(), "{name} left behind");
        }
        assert!(!bin.join(MANIFEST).exists());
        assert_eq!(
            std::fs::read(bin.join("dlssnr-amd").join("models").join("net.bin")).unwrap(),
            b"weights",
            "peso gerado nunca e apagado"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn foreign_file_blocks_without_overwriting() {
        let home = scratch("foreign");
        let bin = fake_suite(&home);
        std::fs::write(bin.join("winmm.dll"), b"someone-elses").unwrap();
        let rec = reconcile(&home, &bin, true, &cfg("mochi", FgMode::Xe(4), "quality"));
        assert!(!rec.staged);
        assert_eq!(rec.warnings.len(), 1);
        assert!(rec.warnings[0].contains("winmm.dll"), "{rec:?}");
        assert_eq!(std::fs::read(bin.join("winmm.dll")).unwrap(), b"someone-elses");
        assert!(!bin.join("OptiScaler.ini").exists());
        assert!(!bin.join(MANIFEST).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn changed_file_stays_and_is_named_on_off() {
        let home = scratch("changed");
        let bin = fake_suite(&home);
        assert!(reconcile(&home, &bin, true, &cfg("mochi", FgMode::Xe(4), "quality")).staged);
        std::fs::write(bin.join("OptiScaler.ini"), b"edited by hand").unwrap();
        let rec = reconcile(&home, &bin, false, &cfg("mochi", FgMode::Off, "quality"));
        assert_eq!(rec.warnings.len(), 1, "{rec:?}");
        assert!(rec.warnings[0].contains("OptiScaler.ini"), "{rec:?}");
        assert_eq!(std::fs::read(bin.join("OptiScaler.ini")).unwrap(), b"edited by hand");
        assert!(!bin.join("winmm.dll").exists());
        assert!(!bin.join(MANIFEST).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn on_without_suite_warns_and_stages_nothing() {
        let home = scratch("nosuite");
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert!(!status(&home).present);
        let rec = reconcile(&home, &bin, true, &cfg("mochi", FgMode::Xe(4), "quality"));
        assert!(!rec.staged);
        assert_eq!(rec.warnings.len(), 1);
        assert!(rec.warnings[0].contains("suite not in"), "{rec:?}");
        assert!(!bin.join("winmm.dll").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn optiscaler_manifest_collision_refuses() {
        let home = scratch("collision");
        let bin = fake_suite(&home);
        std::fs::write(
            bin.join("optiscaler-installed.txt"),
            "optiscaler = 0.9.5\r\nfile = optiscaler AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA dxgi.dll\r\n",
        )
        .unwrap();
        let rec = reconcile(&home, &bin, true, &cfg("mochi", FgMode::Xe(4), "quality"));
        assert!(!rec.staged);
        assert_eq!(rec.warnings.len(), 1);
        assert!(rec.warnings[0].contains("Mods page"), "{rec:?}");
        assert!(!bin.join("winmm.dll").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn manifest_round_trip_whitelist_and_old_format() {
        let m = Manifest {
            version: Some("0.3.5.8.32".into()),
            files: vec![
                ("winmm.dll".into(), "A".repeat(64), Some(11)),
                ("dlssnr-amd/models/net.bin.sha256".into(), "C".repeat(64), Some(5)),
            ],
        };
        assert_eq!(Manifest::parse(&m.text()), m);
        // Formato V4.26 (sem tamanho) continua lido.
        let old = format!("file = {} winmm.dll\r\n", "D".repeat(64));
        assert_eq!(Manifest::parse(&old).files.len(), 1);
        // Nome fora da whitelist nunca entra.
        let evil = format!("file = {} ..\\..\\evil.dll\r\n", "B".repeat(64));
        assert!(Manifest::parse(&evil).files.is_empty());
        let evil2 = format!("file = {} 5 ../evil.dll\r\n", "B".repeat(64));
        assert!(Manifest::parse(&evil2).files.is_empty());
    }

    #[test]
    fn weights_known_names_and_author_launcher_verify() {
        let home = scratch("weights");
        let bin = fake_suite(&home);
        assert!(!weights_present(&home, Some(&bin)));
        std::fs::write(suite_dir(&home).join("dlssnr_on_amd_weights.bin"), b"w").unwrap();
        assert!(weights_present(&home, Some(&bin)));
        // Launcher do autor: so o arquivo pinado verifica.
        assert!(!verify_author_launcher(&home));
        std::fs::write(author_launcher_path(&home), b"not the pinned exe").unwrap();
        assert!(!verify_author_launcher(&home));
        let _ = std::fs::remove_dir_all(&home);
    }
}
