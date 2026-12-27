//! Baking: which parts to build, in which order.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arma_terrain::{GamePath, Skipped};
use arma_terrain_pack::{
    read_icons, Checksum, Digest, Extender, Gap, GapReason, Inputs, Origin, PackError, PartEntry,
    PartKey, SharedPart, SourceName, Terrain, TerrainName,
};

use crate::facts::Facts;
use crate::needs::{self, Needs};
use crate::parts::{self, Built};
use crate::{BakeError, Report, Request, Step, PARTS};

/// Bakes the wanted parts of a terrain into its map pack.
///
/// Parts that are there and still right are kept. Each part is in the pack before the next is
/// begun, so a bake that was stopped goes on where it ended. Waits while another tool extends
/// the pack.
///
/// # Errors
///
/// [`BakeError`] when the world is not known, its file is damaged, the file system refuses, a part
/// cannot be built by this version, or the pack would lose what it has ([`BakeError::Worse`]). Other
/// files that are missing or damaged are listed in [`Report::gaps`].
pub fn bake(request: &Request<'_>, progress: &mut dyn FnMut(Step)) -> Result<Report, BakeError> {
    let wanted = in_order(request.parts)?;
    let facts = Facts::read(request)?;
    let installed = facts.checksums.iter();
    let installed = installed.filter_map(|(pbo, sum)| Some((name_of(pbo)?, *sum)));
    let installed: BTreeMap<SourceName, Checksum> = installed.collect();
    let terrain = Terrain::new(
        TerrainName::new(&facts.about.name)?,
        &facts.about.display_name,
        facts.checksum(&facts.home)?,
        facts.world.size_m(),
    )?;
    let mut pack = Extender::open(request.packs, &terrain, installed.clone(), request.tool)?;

    let mut report = Report {
        folder: terrain.folder(request.packs),
        terrain,
        built: Vec::new(),
        kept: Vec::new(),
        gaps: Vec::new(),
        left_out: BTreeMap::new(),
        no_forest_grid: false,
        unreadable: BTreeMap::new(),
        skipped: skipped(request.files.skipped(), facts.config.skipped()),
    };
    let plans = plan(&wanted, &facts)?;
    // Under the lock, so that no other tool can change the pack in between.
    let there = there(&installed, facts.config.skipped());
    let old_icons = old_icons(&pack)?;
    refuse_worse(&pack, &there, &plans, &old_icons, &facts)?;
    report.no_forest_grid = wanted.contains(&SharedPart::Forest) && facts.world.forest().is_none();
    for plan in &plans {
        let part = plan.part;
        if is_right(&pack, plan) {
            report.kept.push(part);
            progress(Step::Kept(part));
            continue;
        }
        progress(Step::Building(part));
        let built = parts::build(part, &facts)?;
        let damaged = built.unreadable.iter().map(|(path, _)| path.as_str());
        let lost = lost(&pack, part, damaged, &old_icons, &facts);
        if !lost.is_empty() {
            return Err(BakeError::Worse {
                pbos: Vec::new(),
                files: lost.into_iter().collect(),
            });
        }
        if built.left_out > 0 {
            let name = part.key().name().to_owned();
            report.left_out.insert(name, built.left_out);
        }
        let why = built.unreadable.iter();
        report
            .unreadable
            .extend(why.map(|(path, why)| (path.clone(), why.clone())));
        add(&mut pack, plan, built)?;
        report.built.push(part);
        progress(Step::Built(part));
    }
    let entries = report.built.iter().chain(&report.kept);
    let entries = entries.filter_map(|part| pack.pack().index().part(&part.key()));
    let gaps: BTreeSet<Gap> = entries.flat_map(PartEntry::gaps).cloned().collect();
    report.gaps = gaps.into_iter().collect();
    Ok(report)
}

/// The parts with those they are made from, in the order to build them.
fn in_order(parts: &[SharedPart]) -> Result<Vec<SharedPart>, BakeError> {
    let mut open = parts.to_vec();
    let mut wanted = Vec::new();
    while let Some(part) = open.pop() {
        if !PARTS.contains(&part) {
            return Err(BakeError::NotBuildable(part));
        }
        if !wanted.contains(&part) {
            wanted.push(part);
            open.extend(needs::inputs(part));
        }
    }
    Ok(PARTS.into_iter().filter(|p| wanted.contains(p)).collect())
}

/// The PBOs left out, each once.
fn skipped(files: &[Skipped], config: &[Skipped]) -> Vec<Skipped> {
    let mut all = files.to_vec();
    for skipped in config {
        if !all.iter().any(|s| s.file == skipped.file) {
            all.push(skipped.clone());
        }
    }
    all
}

/// The name a pack knows a PBO by; `None` for one it has no way to write.
fn name_of(pbo: &Path) -> Option<SourceName> {
    SourceName::new(&pbo.file_name()?.to_string_lossy()).ok()
}

/// A wanted part and what it would be made from now.
struct Plan {
    part: SharedPart,
    needs: Needs,
    /// All that was looked up for it and for the parts it is made from.
    inputs: Inputs,
}

fn plan(wanted: &[SharedPart], facts: &Facts<'_>) -> Result<Vec<Plan>, BakeError> {
    let mut plans: Vec<Plan> = Vec::new();
    for &part in wanted {
        let needs = needs::of(part, facts)?;
        let mut found = needs.found.clone();
        for input in plans
            .iter()
            .filter(|p| needs::inputs(part).contains(&p.part))
        {
            found.push_str(&input.inputs.sha256.to_string());
        }
        let with = needs.with.iter().filter_map(|pbo| name_of(pbo));
        plans.push(Plan {
            part,
            inputs: Inputs {
                form: needs::FORM,
                sha256: Digest::of(found.as_bytes()),
                with: with.collect(),
            },
            needs,
        });
    }
    Ok(plans)
}

/// Whether the part is there and would be made from the same facts now.
fn is_right(pack: &Extender, plan: &Plan) -> bool {
    let key = plan.part.key();
    pack.usable(&key) && is_same(pack, plan)
}

/// Whether the part in the pack was made from the facts there are now.
fn is_same(pack: &Extender, plan: &Plan) -> bool {
    let index = pack.pack().index();
    let Some(entry) = index.part(&plan.part.key()) else {
        return false;
    };
    if let Some(inputs) = entry.inputs().filter(|i| i.form == plan.inputs.form) {
        return inputs.sha256 == plan.inputs.sha256;
    }
    // Another tool, or none that says: compare which PBOs are used and what is missing.
    let mut now = sources(&plan.needs);
    for input in needs::inputs(plan.part) {
        let input = index.part(&input.key());
        now.extend(input.iter().flat_map(|e| e.sources().keys()).cloned());
    }
    let missing = entry.gaps().iter().filter(|g| g.why == GapReason::Missing);
    let missing = missing.map(|g| g.path.as_str());
    now.iter().eq(entry.sources().keys())
        && missing.eq(plan.needs.missing.iter().map(GamePath::as_str))
}

fn sources(needs: &Needs) -> BTreeSet<SourceName> {
    needs
        .sources
        .iter()
        .filter_map(|pbo| name_of(pbo))
        .collect()
}

/// The installed PBOs without those whose config cannot be read: what it said is as good as gone.
fn there(installed: &BTreeMap<SourceName, Checksum>, damaged: &[Skipped]) -> BTreeSet<SourceName> {
    let mut there: BTreeSet<SourceName> = installed.keys().cloned().collect();
    for pbo in damaged.iter().filter_map(|s| name_of(&s.file)) {
        there.remove(&pbo);
    }
    there
}

/// The names of the icons the pack has a picture of.
fn old_icons(pack: &Extender) -> Result<BTreeSet<String>, PackError> {
    match pack.pack().part(&SharedPart::Icons.key()) {
        Ok(file) => Ok(read_icons(&file)?.into_iter().map(|i| i.name).collect()),
        Err(_) => Ok(BTreeSet::new()),
    }
}

/// Those of the files a part needs and cannot use now that it could use before.
fn lost<'p>(
    pack: &Extender,
    part: SharedPart,
    files: impl Iterator<Item = &'p str>,
    old_icons: &BTreeSet<String>,
    facts: &Facts<'_>,
) -> BTreeSet<String> {
    let index = pack.pack().index();
    let Some(entry) = index.part(&part.key()) else {
        return BTreeSet::new();
    };
    let had = |path: &&str| {
        if part == SharedPart::Icons {
            // A mod may name new pictures that never were there.
            let mut icons = facts.icons.iter();
            return icons.any(|(n, i)| i.texture.as_str() == *path && old_icons.contains(n));
        }
        !entry.gaps().iter().any(|g| g.path == *path)
    };
    files.filter(had).map(str::to_owned).collect()
}

/// Fails when a part would change because a PBO that had a say in it is gone, or would lose a
/// file.
fn refuse_worse(
    pack: &Extender,
    there: &BTreeSet<SourceName>,
    plans: &[Plan],
    old_icons: &BTreeSet<String>,
    facts: &Facts<'_>,
) -> Result<(), BakeError> {
    let mut pbos = BTreeSet::new();
    let mut files = BTreeSet::new();
    for plan in plans {
        let Some(entry) = pack.pack().index().part(&plan.part.key()) else {
            continue;
        };
        if is_same(pack, plan) {
            continue;
        }
        let with = entry.inputs().into_iter().flat_map(|i| &i.with);
        let gone = entry.sources().keys().chain(with);
        pbos.extend(gone.filter(|pbo| !there.contains(pbo)).cloned());
        let missing = plan.needs.missing.iter().map(GamePath::as_str);
        files.extend(lost(pack, plan.part, missing, old_icons, facts));
    }
    if pbos.is_empty() && files.is_empty() {
        return Ok(());
    }
    Err(BakeError::Worse {
        pbos: pbos.into_iter().collect(),
        files: files.into_iter().collect(),
    })
}

fn add(pack: &mut Extender, plan: &Plan, built: Built<'_>) -> Result<(), PackError> {
    let sources: Vec<SourceName> = sources(&plan.needs).into_iter().collect();
    let made_from: Vec<PartKey> = needs::inputs(plan.part).iter().map(|p| p.key()).collect();
    let missing = plan.needs.missing.iter().map(|path| Gap {
        path: path.to_string(),
        why: GapReason::Missing,
    });
    let unreadable = built.unreadable.into_iter().map(|(path, _)| Gap {
        path,
        why: GapReason::Unreadable,
    });
    let gaps: Vec<Gap> = missing.chain(unreadable).collect();
    let origin = Origin {
        sources: &sources,
        made_from: &made_from,
        gaps: &gaps,
        inputs: Some(&plan.inputs),
    };
    pack.add(&plan.part.key(), "parquet", &origin, built.write)
}
