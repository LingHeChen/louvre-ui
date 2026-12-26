//! The package contains the resolved runtime plan, never a project directory.
//! The only bytecode reader is the native application loading its own image.
use super::{Metadata, Result};
use crate::{Project, fail, project};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use flate2::read::ZlibDecoder;
use louvre_ui::{Bundle, Module, Runtime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAGIC: &[u8; 16] = b"LOUVRE-APP-0001!";
const FOOTER: u64 = 32 + 8 + MAGIC.len() as u64;
const MAX_PACKED: usize = 64 * 1024 * 1024;
const MAX_RAW: usize = 128 * 1024 * 1024;
const MAX_IMAGES: usize = 32 * 1024 * 1024;
const VERSION: &str = env!("CARGO_PKG_VERSION");
mod compression;

type EncodedFiles = BTreeMap<String, String>;
type Files = BTreeMap<String, Vec<u8>>;

#[derive(Serialize, Deserialize)]
struct Contribution {
    id: String,
    entry: String,
    slot: String,
    grants: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Payload {
    cli: String,
    pub metadata: Metadata,
    settings: crate::stdlib::Settings,
    entry: String,
    app: EncodedFiles,
    imports: louvre_ui::Imports,
    native: crate::native::Images,
    pub licenses: BTreeMap<String, String>,
    plugins: BTreeMap<String, EncodedFiles>,
    modules: Vec<Contribution>,
    images: EncodedFiles,
}

fn encode_files(files: &Files) -> EncodedFiles {
    files
        .iter()
        .map(|(path, bytes)| (path.clone(), B64.encode(bytes)))
        .collect()
}

fn decode(files: EncodedFiles) -> Result<Files> {
    files
        .into_iter()
        .map(|(path, data)| Ok((path, B64.decode(data)?)))
        .collect()
}

fn images(base: &Path, assets: &[String]) -> Result<EncodedFiles> {
    if assets.len() > 512 {
        return Err("at most 512 image files can be packaged".into());
    }
    let mut budget = MAX_IMAGES;
    let mut images = BTreeMap::new();
    for name in assets {
        if name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err(format!("asset must be a relative slash path: {name}").into());
        }
        let mut file = base.to_path_buf();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            file.push(part);
            if parts.peek().is_some() {
                project::directory(&file)?;
            }
        }
        let attr = file.symlink_metadata().map_err(|e| fail(&file, e))?;
        if !attr.is_file() || attr.len() > budget as u64 {
            return Err(fail(
                &file,
                "expected a regular image file within the 32 MiB total limit",
            ));
        }
        let mut bytes = Vec::new();
        File::open(&file)?
            .take(budget as u64 + 1)
            .read_to_end(&mut bytes)?;
        budget = budget
            .checked_sub(bytes.len())
            .ok_or("image limit exceeded")?;
        if images.insert(name.clone(), B64.encode(bytes)).is_some() {
            return Err(fail(&file, "duplicate asset"));
        }
    }
    Ok(images)
}

fn plugin_id(id: &str) -> Result<&str> {
    Ok(id.rsplit_once('.').ok_or("invalid plugin contribution")?.0)
}

fn restore_shared(images: &mut crate::native::Images) -> Result<()> {
    use crate::native::Program;
    let mut budget = MAX_RAW;
    let mut copies = Vec::new();
    for (name, image) in images.iter() {
        match &image.program {
            Program::Shared(target) => {
                let Some(Program::External(bytes)) = images.get(target).map(|i| &i.program) else {
                    return Err("missing or indirect shared worker".into());
                };
                budget = budget
                    .checked_sub(bytes.len())
                    .ok_or("shared workers too large")?;
                copies.push((name.clone(), bytes.clone()));
            }
            Program::External(bytes) => {
                budget = budget.checked_sub(bytes.len()).ok_or("workers too large")?;
            }
            _ => {}
        }
    }
    for (name, bytes) in copies {
        images.get_mut(&name).unwrap().program = Program::External(bytes);
    }
    Ok(())
}

impl Payload {
    #[cfg(test)]
    pub fn build(
        project: &Project,
        metadata: Metadata,
        base: &Path,
        assets: &[String],
    ) -> Result<Self> {
        let plan = crate::optimize::Plan::new(project, crate::optimize::Mode::Auto)?;
        Self::from_plan(project, &plan, metadata, base, assets)
    }

    pub fn from_plan(
        project: &Project,
        plan: &crate::optimize::Plan,
        metadata: Metadata,
        base: &Path,
        assets: &[String],
    ) -> Result<Self> {
        let manifest = (!project.single)
            .then(|| crate::manifest::load(base))
            .transpose()?;
        let mut settings = crate::stdlib::Settings::read(base, manifest.as_ref(), true)?;
        settings.name = metadata.name.clone();
        settings.version = metadata.version.clone();
        settings.identifier = metadata.identifier.clone();
        let mut plugins = BTreeMap::new();
        let mut modules = Vec::new();
        for module in project.plugins.modules() {
            let plugin = plugin_id(module.id())?;
            if !plugins.contains_key(plugin) {
                plugins.insert(plugin.to_owned(), encode_files(&plan.plugins[plugin].code));
            }
            modules.push(Contribution {
                id: module.id().to_owned(),
                slot: module.slot().to_owned(),
                entry: module.bundle().entry().to_owned(),
                grants: module.grants().clone(),
            });
        }
        let linked = plan.linked();
        Ok(Self {
            cli: VERSION.into(),
            metadata,
            settings,
            entry: project.app.entry().to_owned(),
            app: encode_files(&plan.app.code),
            imports: plan.app.bundle.imports().clone(),
            native: plan
                .native
                .iter()
                .map(|(name, image)| {
                    let mut target =
                        image.deploy(linked.get(name.as_str()).copied(), plan.shared.get(name));
                    if plan.in_process.contains(name) {
                        target.program = crate::native::Program::InProcess(name.clone());
                    }
                    (name.clone(), target)
                })
                .collect(),
            licenses: project
                .installed
                .licenses
                .iter()
                .filter(|(id, _)| {
                    id.split_once(' ')
                        .is_some_and(|(pkg, _)| plan.packages.contains(pkg))
                })
                .map(|(name, license)| (name.clone(), license.clone()))
                .collect(),
            plugins,
            modules,
            images: images(base, assets)?,
        })
    }

    /// Never invoked on a user-supplied package path. Source files and local
    /// plugins always take the text-only loader, including in development.
    pub fn into_app(self) -> Result<(Runtime, Files)> {
        self.with_pool(&crate::native::Pool::default())
    }

    pub fn with_pool(mut self, pool: &crate::native::Pool) -> Result<(Runtime, Files)> {
        if self.cli != VERSION || self.modules.len() > Module::MAX_MODULES {
            return Err("incompatible Louvre UI runtime or module count".into());
        }
        restore_shared(&mut self.native)?;
        super::runners::validate(&self.native)?;
        let root = Bundle::from_trusted_bytecode(self.entry, decode(self.app)?)?
            .with_imports(self.imports)?;
        for name in self.native.keys() {
            crate::deps::ensure_name(name)?;
            if !root
                .imports()
                .get("")
                .is_some_and(|map| map.contains_key(name))
            {
                return Err("unexpected native capability in package".into());
            }
        }
        let mut shared = BTreeMap::new();
        let mut modules = Vec::new();
        for item in self.modules {
            let id = plugin_id(&item.id)?;
            if let Some(files) = self.plugins.remove(id) {
                shared.insert(
                    id.to_owned(),
                    Bundle::from_trusted_bytecode(item.entry.clone(), decode(files)?)?,
                );
            }
            let bundle = shared
                .get(id)
                .ok_or("missing compiled plugin")?
                .with_entry(&item.entry)?;
            let module = item
                .grants
                .into_iter()
                .fold(Module::new(item.id, item.slot, bundle), Module::grant);
            modules.push(module);
        }
        let host = crate::stdlib::configure(pool.bind(Project::host()?)?, &self.settings, pool)?;
        let runtime = pool.stage(&self.native, || host.load_project(root, modules))?;
        Ok((runtime, decode(self.images)?))
    }

    // The development CLI uses the original approved workers. The actual
    // linked executable is checked separately in its staging directory.
    pub(super) fn preview(mut self, plan: &crate::optimize::Plan) -> Result<(Runtime, Files)> {
        for (name, image) in &mut self.native {
            let installed = plan.native.get(name).ok_or("unknown native worker")?;
            image.approval = installed.approval.clone();
            if matches!(
                image.program,
                crate::native::Program::Linked(_) | crate::native::Program::InProcess(_)
            ) {
                *image = installed.clone();
            }
        }
        self.into_app()
    }

    pub(super) fn breakdown(
        mut self,
        cache: &crate::optimize::BuildCache,
    ) -> Result<serde_json::Value> {
        // Only built-ins have a compact deployment form. Include every
        // serialized field and the actual worker images in the identity.
        let compact = cfg!(louvre_runners)
            && self
                .native
                .values()
                .any(|image| matches!(image.program, crate::native::Program::Bundled(_)));
        let identity = compact.then(|| serde_json::to_vec(&self)).transpose()?;
        let mut measure = || self.encoded(cache).map(|(bytes, raw)| (bytes.len(), raw));
        let (packed, raw) = match identity {
            Some(input) => cache.measurement(&input, measure)?,
            None => measure()?,
        };
        let image_sizes = self
            .images
            .iter()
            .map(|(key, bytes)| Ok((key, B64.decode(bytes)?.len())))
            .collect::<Result<BTreeMap<_, _>>>()?;
        Ok(serde_json::json!({
            "payload_bytes": packed,
            "payload_raw_bytes": raw,
            "image_bytes": image_sizes.values().sum::<usize>(),
            "images": image_sizes,
            "license_bytes": self.licenses.values().map(String::len).sum::<usize>(),
        }))
    }

    #[cfg(test)]
    pub fn encode(&mut self) -> Result<Vec<u8>> {
        Ok(self.encoded(&Default::default())?.0)
    }

    pub(super) fn encoded(
        &mut self,
        cache: &crate::optimize::BuildCache,
    ) -> Result<(Vec<u8>, usize)> {
        for image in self.native.values_mut() {
            image.materialize(cache)?;
        }
        let raw = serde_json::to_string(self)?;
        if raw.len() > MAX_RAW {
            return Err("application exceeds the 128 MiB uncompressed size limit".into());
        }
        let mut bytes = compression::encode(&raw, cache)?;
        let len = bytes.len();
        if len > MAX_PACKED {
            return Err("application exceeds the 64 MiB compressed size limit".into());
        }
        let sum = Sha256::digest(&bytes);
        bytes.extend_from_slice(&sum);
        bytes.extend_from_slice(&(len as u64).to_le_bytes());
        bytes.extend_from_slice(MAGIC);
        Ok((bytes, raw.len()))
    }

    /// A footer allows a platform runner and its data to share one file.
    /// The checksum detects accidental corruption. It is not a signature.
    pub fn read(reader: &mut (impl Read + Seek)) -> Result<Option<Self>> {
        let end = reader.seek(SeekFrom::End(0))?;
        if end < FOOTER {
            return Ok(None);
        }
        reader.seek(SeekFrom::End(-(FOOTER as i64)))?;
        let mut footer = [0u8; FOOTER as usize];
        reader.read_exact(&mut footer)?;
        if &footer[40..] != MAGIC {
            return Ok(None);
        }
        let size = u64::from_le_bytes(footer[32..40].try_into()?);
        if size > MAX_PACKED as u64 || size > end - FOOTER {
            return Err("invalid application length".into());
        }
        reader.seek(SeekFrom::Start(end - FOOTER - size))?;
        let mut packed = vec![0; size as usize];
        reader.read_exact(&mut packed)?;
        if Sha256::digest(&packed)[..] != footer[..32] {
            return Err("application checksum mismatch".into());
        }
        let mut raw = Vec::new();
        ZlibDecoder::new(&packed[..])
            .take(MAX_RAW as u64 + 1)
            .read_to_end(&mut raw)?;
        if raw.len() > MAX_RAW {
            return Err("invalid application size".into());
        }
        Ok(Some(serde_json::from_slice(&raw)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{Image, Images, Program};
    fn image(program: Program, grant: &str) -> Image {
        Image {
            program,
            methods: BTreeSet::from([grant.to_string()]),
            approval: None,
        }
    }

    #[test]
    fn shared_worker_references_are_one_hop_and_preserve_separate_grants() -> Result<()> {
        let mut images = Images::from([
            (
                "reader".into(),
                image(Program::External("AQ==".into()), "read"),
            ),
            (
                "writer".into(),
                image(Program::Shared("reader".into()), "write"),
            ),
        ]);
        restore_shared(&mut images)?;
        assert_eq!(images["reader"].program, images["writer"].program);
        assert_ne!(images["reader"].methods, images["writer"].methods);
        for dest in ["writer", "missing", "reader"] {
            images.insert(
                "writer".into(),
                image(Program::Shared(dest.into()), "write"),
            );
            images.insert(
                "reader".into(),
                image(Program::Shared("writer".into()), "read"),
            );
            assert!(restore_shared(&mut images).is_err());
        }
        Ok(())
    }
}
