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
//! Os pesos da rede neural NAO vem na suite: sao gerados localmente pelo
//! launcher do autor a partir do `nvngx_dlssnr.dll` do proprio usuario.
//! O BIGBIG nao fornece esse arquivo. O launcher do autor e guardado em
//! `amdnr\` e nunca executado por nos. Licencas: AMDNR GPL-3.0 com credito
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
    pub name: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha: &'static str,
    /// Zip para extrair em `amdnr\` (o exe do autor fica guardado como esta).
    pub extract: bool,
}

pub const ASSETS: [Asset; 3] = [
    Asset {
        name: "AMDNR-v0.3.5.8.32.zip",
        url: "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/AMDNR-v0.3.5.8.32.zip",
        bytes: 451_275_821,
        sha: "007CDF3CE4054096EC39B918C8A1EBD6C798757D0F5EBEB74FF8D55D621A5B6F",
        extract: true,
    },
    Asset {
        name: "AMDNR-Mochi-0.1.1-component.zip",
        url: "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/AMDNR-Mochi-0.1.1-component.zip",
        bytes: 126_760_892,
        sha: "60649599EA2CF897E217B961668D3C129A54A87D6688CE14EE1952C9143E04AE",
        extract: true,
    },
    Asset {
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

/// Os nomes que o staging pode colocar em `bin\`: o proxy, o ini gerado e
/// os dois companions pequenos da suite. Um nome fora daqui lido do
/// manifesto e descartado, para manifesto alterado nunca apagar outra coisa.
pub const STAGED_FILES: [&str; 4] = [
    "winmm.dll",
    "OptiScaler.ini",
    "AMDNRFinalImageFlow.dll",
    "MochizukiNrRuntime.dll",
];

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
    }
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
    let say = |s: String| {
        if let Ok(mut p) = progress.lock() {
            *p = s;
        }
    };
    let dir = suite_dir(home);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut lines = Vec::new();
    for asset in &ASSETS {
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
    for asset in ASSETS.iter().filter(|a| a.extract) {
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
    std::fs::write(dir.join(MARKER), marker)?;
    if !status(home).present {
        bail!("AMDNR suite extracted but OptiScaler.dll/OptiScaler.ini are not in {}", dir.display());
    }
    lines.push(format!(
        "AMDNR {SUITE_VERSION}: suite ready in {} (external, by 3zwr1; weights not included)",
        dir.display()
    ));
    Ok(lines)
}

/// O manifesto do staging: versao da suite + cada arquivo com seu SHA-256.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub version: Option<String>,
    pub files: Vec<(String, String)>, // (nome em bin, sha256)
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
                    let mut p = value.splitn(2, ' ');
                    let (Some(sha), Some(name)) = (p.next(), p.next()) else { continue };
                    let name = name.trim();
                    if sha.len() == 64
                        && sha.bytes().all(|b| b.is_ascii_hexdigit())
                        && STAGED_FILES.iter().any(|n| n.eq_ignore_ascii_case(name))
                    {
                        m.files.push((name.to_owned(), sha.to_ascii_uppercase()));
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
        for (name, sha) in &self.files {
            out.push_str(&format!("file = {sha} {name}\r\n"));
        }
        out
    }

    pub fn load(bin: &Path) -> Manifest {
        std::fs::read_to_string(bin.join(MANIFEST)).map(|t| Manifest::parse(&t)).unwrap_or_default()
    }

    fn has(&self, name: &str) -> bool {
        self.files.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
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

/// O multiplicador pedido pelo picker `amd_neural_fg` (`off|3x|4x|5x|6x`).
pub fn fg_factor(choice: &str) -> Option<u32> {
    match choice.trim().to_ascii_lowercase().as_str() {
        "3x" => Some(3),
        "4x" => Some(4),
        "5x" => Some(5),
        "6x" => Some(6),
        _ => None,
    }
}

/// (passes, working scale) do preset `amd_neural_preset`, nas chaves reais
/// `[DlssNr] Passes`/`WorkingScale` do ini da suite: quality 3 passes em
/// escala cheia, balanced 2 em 85, lowlatency 1 em 67. Desconhecido cai
/// em quality (o padrao do picker).
pub fn preset_passes(preset: &str) -> (&'static str, &'static str) {
    match preset.trim().to_ascii_lowercase().as_str() {
        "balanced" => ("2", "85"),
        "lowlatency" => ("1", "67"),
        _ => ("3", "100"),
    }
}

/// O `bin\OptiScaler.ini` gerado: o template da suite com as chaves reais
/// ajustadas (secoes/chaves conferidas no ini da 0.3.5.8.32: `[FrameGen]`,
/// `[XeFG] InterpolationCount/OverrideInterpolationCount/
/// MaxInterpolatedFrames/UnlockMFG/IgnoreInitChecks/AllowOnThisGame/
/// UIComposition`, `[DlssNr] Enabled/NrBackend/Passes/WorkingScale/
/// AmdPlacement`, `[Inputs]`, `[Libraries]` apontando para a suite em
/// `amdnr\` em vez de copiar centenas de MB para `bin\`).
pub fn ini_text(template: &str, suite: &Path, fg: Option<u32>, preset: &str) -> String {
    let lib = |name: &str| suite.join("OptiScaler").join(name).display().to_string();
    let (passes, scale) = preset_passes(preset);
    let mut keys: Vec<(&str, &str, String)> = vec![
        ("DlssNr", "Enabled", "true".into()),
        ("DlssNr", "NrBackend", "mochizuki".into()),
        ("DlssNr", "Passes", passes.into()),
        ("DlssNr", "WorkingScale", scale.into()),
        ("DlssNr", "AmdPlacement", "pre".into()),
        ("Inputs", "EnableFfxInputs", "true".into()),
        ("Inputs", "EnableXeSSInputs", "true".into()),
        ("Libraries", "XeFGPath", lib("libxess_fg.dll")),
        ("Libraries", "XeLLPath", lib("libxell.dll")),
        ("Libraries", "XeSSPath", lib("libxess.dll")),
        ("Libraries", "FfxDx12SRPath", lib("amd_fidelityfx_upscaler_dx12.dll")),
        ("Libraries", "FfxDx12FGPath", lib("amd_fidelityfx_framegeneration_dx12.dll")),
        ("Libraries", "FfxDx12Path", lib("amd_fidelityfx_loader_dx12.dll")),
    ];
    match fg {
        Some(n) if n >= 3 => {
            let interp = (n - 1).to_string();
            keys.extend([
                ("FrameGen", "Enabled", "true".into()),
                ("FrameGen", "FGInput", "xefg".into()),
                ("FrameGen", "FGOutput", "xefg".into()),
                ("FrameGen", "AllowXeFGWithNativeXeFG", "true".into()),
                ("XeFG", "InterpolationCount", interp.clone()),
                ("XeFG", "OverrideInterpolationCount", interp.clone()),
                ("XeFG", "MaxInterpolatedFrames", interp),
                ("XeFG", "UnlockMFG", "true".into()),
                ("XeFG", "IgnoreInitChecks", "true".into()),
                ("XeFG", "AllowOnThisGame", "true".into()),
                ("XeFG", "UIComposition", "auto".into()),
            ]);
        }
        _ => {
            keys.push(("FrameGen", "Enabled", "false".into()));
            keys.push(("XeFG", "UnlockMFG", "false".into()));
        }
    }
    let refs: Vec<(&str, &str, &str)> =
        keys.iter().map(|(s, k, v)| (*s, *k, v.as_str())).collect();
    crate::optiscaler::set_keys(template, &refs)
}

/// Remove o que o manifesto nomeia e esta inalterado; alterado fica e e
/// nomeado. Devolve os avisos (arquivos mantidos).
fn remove_staged(bin: &Path) -> Vec<String> {
    let m = Manifest::load(bin);
    let mut warnings = Vec::new();
    for (name, sha) in &m.files {
        let path = bin.join(name);
        match sha_of(&path) {
            None if !path.exists() => {}
            Some(got) if &got == sha => {
                if let Err(e) = std::fs::remove_file(&path) {
                    warnings.push(format!("amdneural: {name} not removed ({e})"));
                }
            }
            _ => warnings.push(format!(
                "amdneural: {name} changed since it was staged; left in {}",
                bin.display()
            )),
        }
    }
    let _ = std::fs::remove_file(bin.join(MANIFEST));
    warnings
}

/// Reconcilia o proxy em `bin\` com o interruptor, a cada Play (depois dos
/// inis do titulo, antes do spawn). Nunca bloqueia o Play: devolve avisos
/// (vazio = tudo como pedido) e em qualquer falha o jogo abre sem proxy,
/// sem nada pela metade.
pub fn reconcile(home: &Path, bin: &Path, on: bool, fg: Option<u32>, preset: &str) -> Vec<String> {
    if !on {
        return remove_staged(bin);
    }
    let suite = suite_dir(home);
    if !status(home).present {
        // Ligado sem suite: tira um proxy velho nosso e avisa; baixar e
        // so pelo botao da aba AMD, nunca aqui.
        let mut warnings = remove_staged(bin);
        warnings.push(format!(
            "amdneural: suite not in {} (download it on the AMD tab); playing without the proxy",
            suite.display()
        ));
        return warnings;
    }
    // Colisao com o OptiScaler/MFG Unlocker da pagina Mods: os nomes sao
    // os mesmos, um removeria o arquivo do outro. Recusa nomeando.
    let other = crate::optiscaler::Manifest::load(bin);
    if other.optiscaler.is_some() || other.unlocker.is_some() || !other.files.is_empty() {
        return vec![
            "amdneural: OptiScaler/MFG Unlocker from the Mods page is installed in bin; \
             AMD Neural refused (turn that off first); playing without the proxy"
                .into(),
        ];
    }
    let manifest = Manifest::load(bin);
    // Arquivo estranho no lugar (sem manifesto nosso): nunca sobrescrever.
    let foreign: Vec<&str> = STAGED_FILES
        .iter()
        .copied()
        .filter(|name| bin.join(name).exists() && !manifest.has(name))
        .collect();
    if !foreign.is_empty() {
        return vec![format!(
            "amdneural: {} in {} was not put there by the launcher; AMD Neural refused, \
             nothing overwritten; playing without the proxy",
            foreign.join(", "),
            bin.display()
        )];
    }
    match stage(&suite, bin, fg, preset) {
        Ok(()) => Vec::new(),
        Err(e) => {
            // Rollback: nada do que tentamos colocar fica pela metade.
            let mut warnings = remove_staged(bin);
            warnings.push(format!("amdneural: staging failed ({e:#}); playing without the proxy"));
            warnings
        }
    }
}

/// Coloca proxy + ini + companions e o manifesto por ultimo, cada arquivo
/// conferido por SHA-256 depois de copiado. Erro em qualquer passo volta
/// para o rollback do [`reconcile`].
fn stage(suite: &Path, bin: &Path, fg: Option<u32>, preset: &str) -> Result<()> {
    std::fs::create_dir_all(bin)?;
    let template = std::fs::read_to_string(suite.join("OptiScaler.ini"))
        .context("reading the suite OptiScaler.ini template")?;
    let ini = ini_text(&template, suite, fg, preset);
    // (origem ou texto, nome em bin)
    let mut placed: Vec<(String, String)> = Vec::new();
    let put_file = |from: &Path, name: &str, placed: &mut Vec<(String, String)>| -> Result<()> {
        let to = bin.join(name);
        std::fs::copy(from, &to).with_context(|| format!("copying to {}", to.display()))?;
        let got = sha_of(&to).with_context(|| format!("hashing {}", to.display()))?;
        let want = sha_of(from).with_context(|| format!("hashing {}", from.display()))?;
        if got != want {
            bail!("{} failed its SHA-256 check after copying", to.display());
        }
        placed.push((name.to_owned(), got));
        Ok(())
    };
    put_file(&suite.join("OptiScaler.dll"), "winmm.dll", &mut placed)?;
    let ini_path = bin.join("OptiScaler.ini");
    std::fs::write(&ini_path, &ini).with_context(|| format!("writing {}", ini_path.display()))?;
    let ini_sha = sha_of(&ini_path).context("hashing the generated OptiScaler.ini")?;
    placed.push(("OptiScaler.ini".to_owned(), ini_sha));
    for companion in ["AMDNRFinalImageFlow.dll", "MochizukiNrRuntime.dll"] {
        let from = suite.join(companion);
        if from.is_file() {
            put_file(&from, companion, &mut placed)?;
        }
    }
    let version = std::fs::read_to_string(suite.join(MARKER))
        .ok()
        .and_then(|_| status(suite.parent().unwrap_or(suite)).version)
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

    /// Uma suite falsa minima em `<home>\amdnr\` + `bin\` vazio.
    fn fake_suite(home: &Path) -> PathBuf {
        let suite = suite_dir(home);
        std::fs::create_dir_all(suite.join("OptiScaler")).unwrap();
        std::fs::write(suite.join("OptiScaler.dll"), b"proxy-bytes").unwrap();
        std::fs::write(
            suite.join("OptiScaler.ini"),
            "[FrameGen]\r\nEnabled = auto\r\nFGInput = auto\r\nFGOutput = auto\r\n\r\n[XeFG]\r\nInterpolationCount = auto\r\nUnlockMFG = auto\r\n\r\n[DlssNr]\r\nNrBackend = auto\r\nEnabled = false\r\nPasses = auto\r\nWorkingScale = auto\r\nAmdPlacement = pre\r\n\r\n[Inputs]\r\nEnableFfxInputs = auto\r\nEnableXeSSInputs = auto\r\n\r\n[Libraries]\r\nXeFGPath = auto\r\nXeLLPath = auto\r\n",
        )
        .unwrap();
        std::fs::write(suite.join("AMDNRFinalImageFlow.dll"), b"flow").unwrap();
        std::fs::write(suite.join("MochizukiNrRuntime.dll"), b"mochi").unwrap();
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        bin
    }

    #[test]
    fn descriptors_are_the_pinned_official_assets() {
        assert_eq!(ASSETS.len(), 3);
        assert_eq!(ASSETS[0].bytes, 451_275_821);
        assert_eq!(ASSETS[1].bytes, 126_760_892);
        assert_eq!(ASSETS[2].bytes, 79_412_144);
        for a in &ASSETS {
            assert!(a.url.starts_with(
                "https://github.com/3zwr1/AMD-NR---OptiScaler/releases/download/Alpha0.3.5.8.32/"
            ));
            assert!(a.url.ends_with(a.name));
            assert_eq!(a.sha.len(), 64);
        }
        assert_eq!(fg_factor("off"), None);
        assert_eq!(fg_factor("3x"), Some(3));
        assert_eq!(fg_factor("6x"), Some(6));
        assert_eq!(fg_factor("2x"), None);
        assert_eq!(preset_passes("quality"), ("3", "100"));
        assert_eq!(preset_passes("balanced"), ("2", "85"));
        assert_eq!(preset_passes("lowlatency"), ("1", "67"));
    }

    #[test]
    fn ini_uses_the_suites_real_keys() {
        let home = scratch("ini");
        let bin = fake_suite(&home);
        let _ = bin;
        let template = std::fs::read_to_string(suite_dir(&home).join("OptiScaler.ini")).unwrap();
        let out = ini_text(&template, &suite_dir(&home), Some(4), "quality");
        for want in [
            "Enabled=true",
            "FGInput=xefg",
            "FGOutput=xefg",
            "InterpolationCount=3",
            "OverrideInterpolationCount=3",
            "MaxInterpolatedFrames=3",
            "UnlockMFG=true",
            "IgnoreInitChecks=true",
            "AllowOnThisGame=true",
            "NrBackend=mochizuki",
            "Passes=3",
            "WorkingScale=100",
            "EnableFfxInputs=true",
        ] {
            assert!(out.contains(want), "missing {want} in:\n{out}");
        }
        assert!(out.contains("libxess_fg.dll"), "{out}");
        // Sem FG: FrameGen desligado no ini, neural continua.
        let out = ini_text(&template, &suite_dir(&home), None, "lowlatency");
        assert!(out.contains("[FrameGen]\r\nEnabled=false"), "{out}");
        assert!(out.contains("Passes=1") && out.contains("WorkingScale=67"), "{out}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn on_stages_proxy_ini_and_manifest_off_removes_unchanged() {
        let home = scratch("onoff");
        let bin = fake_suite(&home);
        assert!(status(&home).present);
        let warnings = reconcile(&home, &bin, true, Some(4), "quality");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(std::fs::read(bin.join("winmm.dll")).unwrap(), b"proxy-bytes");
        assert!(bin.join("OptiScaler.ini").is_file());
        assert!(bin.join("AMDNRFinalImageFlow.dll").is_file());
        assert!(bin.join("MochizukiNrRuntime.dll").is_file());
        let m = Manifest::load(&bin);
        assert_eq!(m.files.len(), 4);
        for (name, sha) in &m.files {
            assert_eq!(sha_of(&bin.join(name)).as_deref(), Some(sha.as_str()), "{name}");
        }
        // Ligar de novo (outro preset): reconcilia sem estranho.
        let warnings = reconcile(&home, &bin, true, Some(6), "balanced");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(std::fs::read_to_string(bin.join("OptiScaler.ini")).unwrap().contains("InterpolationCount=5"));
        // Desligar: some tudo que e nosso e inalterado, manifesto junto.
        let warnings = reconcile(&home, &bin, false, None, "quality");
        assert!(warnings.is_empty(), "{warnings:?}");
        for name in STAGED_FILES {
            assert!(!bin.join(name).exists(), "{name} left behind");
        }
        assert!(!bin.join(MANIFEST).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn foreign_file_blocks_without_overwriting() {
        let home = scratch("foreign");
        let bin = fake_suite(&home);
        std::fs::write(bin.join("winmm.dll"), b"someone-elses").unwrap();
        let warnings = reconcile(&home, &bin, true, Some(4), "quality");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("winmm.dll"), "{warnings:?}");
        assert_eq!(std::fs::read(bin.join("winmm.dll")).unwrap(), b"someone-elses");
        assert!(!bin.join("OptiScaler.ini").exists());
        assert!(!bin.join(MANIFEST).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn changed_file_stays_and_is_named_on_off() {
        let home = scratch("changed");
        let bin = fake_suite(&home);
        assert!(reconcile(&home, &bin, true, Some(4), "quality").is_empty());
        std::fs::write(bin.join("OptiScaler.ini"), b"edited by hand").unwrap();
        let warnings = reconcile(&home, &bin, false, None, "quality");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("OptiScaler.ini"), "{warnings:?}");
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
        let warnings = reconcile(&home, &bin, true, Some(4), "quality");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("suite not in"), "{warnings:?}");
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
        let warnings = reconcile(&home, &bin, true, Some(4), "quality");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Mods page"), "{warnings:?}");
        assert!(!bin.join("winmm.dll").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn manifest_round_trip_and_whitelist() {
        let m = Manifest {
            version: Some("0.3.5.8.32".into()),
            files: vec![("winmm.dll".into(), "A".repeat(64))],
        };
        assert_eq!(Manifest::parse(&m.text()), m);
        // Nome fora da whitelist nunca entra (manifesto alterado nao apaga
        // arquivo de fora do conjunto).
        let evil = format!("file = {} ..\\..\\evil.dll\r\n", "B".repeat(64));
        assert!(Manifest::parse(&evil).files.is_empty());
    }
}
