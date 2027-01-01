//! Unidades e impressoras deste computador compartilhadas com as sessões RDP (canal RDPDR).

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use ironrdp_rdpdr_native::{
    LogicalDrive, LogicalDriveSelection, LogicalDriveSet, WindowsPrinterRedirection,
    WindowsPrinterSelection, WindowsRdpdrBackendFactory,
};

use crate::models::RdpLocalResources;

/// Letras das unidades deste computador, sem acessar os volumes.
pub fn local_drives() -> BTreeSet<char> {
    LogicalDriveSelection::new(LogicalDriveSet::ALL)
        .mapped()
        .iter()
        .map(LogicalDrive::letter)
        .collect()
}

/// Letras escolhidas em `drives_to_redirect`, ou `None` para todas as unidades.
///
/// Lista ausente, vazia ou com `*` significa todas. Um item que não seja uma letra de unidade é
/// ignorado, sem ampliar a escolha.
pub fn selected_drives(drives: Option<&[String]>) -> Option<BTreeSet<char>> {
    let drives = drives.filter(|drives| !drives.is_empty())?;
    if drives.iter().any(|drive| drive.trim() == "*") {
        return None;
    }
    Some(
        drives
            .iter()
            .filter_map(|drive| {
                let name = drive.trim().trim_end_matches('\\');
                let letter = name.chars().next()?;
                LogicalDrive::is_drive_letter_name(name).then(|| letter.to_ascii_uppercase())
            })
            .collect(),
    )
}

/// Inclui ou retira uma unidade da escolha. Partindo de "todas", fica só a unidade indicada.
pub fn toggle_drive(drives: Option<&[String]>, letter: char) -> Vec<String> {
    let mut selected = selected_drives(drives).unwrap_or_default();
    if !selected.remove(&letter) {
        selected.insert(letter);
    }
    selected.iter().map(|letter| format!("{letter}:")).collect()
}

/// Dispositivos que a sessão anuncia ao servidor, ou `None` se nada for compartilhado.
///
/// A lista é relida a cada conexão, então unidades e impressoras novas entram ao reconectar.
pub fn backend_factory(
    resources: &RdpLocalResources,
) -> Result<Option<WindowsRdpdrBackendFactory>> {
    if !resources.redirect_drives && !resources.redirect_printers {
        return Ok(None);
    }
    let mut factory = WindowsRdpdrBackendFactory::from_drives(Vec::new())
        .context("Falha ao preparar o compartilhamento de dispositivos")?;
    if resources.redirect_drives {
        let selected = selected_drives(resources.drives_to_redirect.as_deref());
        factory = factory
            .with_logical_drives(LogicalDriveSelection::from_letters(
                selected.is_none(),
                selected.unwrap_or_default(),
            ))
            .context("Falha ao preparar as unidades compartilhadas")?;
    }
    if resources.redirect_printers {
        factory = factory
            .with_printer_redirection(WindowsPrinterRedirection::new(WindowsPrinterSelection::All));
    }
    Ok(Some(factory))
}
