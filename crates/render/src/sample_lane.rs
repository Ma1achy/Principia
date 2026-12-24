//! The sample lanes: values beside the stored records, one element a sample or one table for them all, that a stain reads through functions of its
//! own ([`Lane::read_fns`]). The assembler places a lane's block only where a node calls one of them, and only that
//! stain's pipeline binds the buffer, so every other stain is the shader it was.

/// A lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// Each sample's step count in the interval that ends at the landing shown ([`crate::interval_steps`]).
    Steps,
    /// Each sample's Chazy fields ([`crate::chazy_lane`]).
    Chazy,
    /// The march's uniforms as sent and as its device received them, one table ([`crate::uniform_echo`]).
    Echo,
}

/// How many lanes there are.
pub const LANES: usize = 3;

impl Lane {
    /// Every lane, in the order their blocks are placed, each at its own index `lane as usize`.
    pub const ALL: [Lane; LANES] = [Lane::Steps, Lane::Chazy, Lane::Echo];

    /// The WGSL the assembler places: the binding, the private index of the sample, and the functions a node calls.
    pub const fn block(self) -> &'static str {
        match self {
            Lane::Steps => crate::interval_steps::BLOCK,
            Lane::Chazy => crate::chazy_lane::LANE_WGSL,
            Lane::Echo => crate::uniform_echo::BLOCK,
        }
    }

    /// The functions a node calls.
    pub const fn read_fns(self) -> &'static [&'static str] {
        match self {
            Lane::Steps => &[crate::interval_steps::READ_FN],
            Lane::Chazy => &[
                crate::chazy_lane::READ_FN,
                crate::chazy_lane::DECIDED_FN,
                crate::chazy_lane::CHANGED_FN,
            ],
            Lane::Echo => &[
                crate::uniform_echo::KNOWN_FN,
                crate::uniform_echo::UV_FN,
                crate::uniform_echo::MARCH_FN,
                crate::uniform_echo::READ_FN,
                crate::uniform_echo::THRESHOLD_FN,
            ],
        }
    }

    /// The lane's name, its buffer's label.
    pub const fn label(self) -> &'static str {
        match self {
            Lane::Steps => "interval steps",
            Lane::Chazy => "chazy lane",
            Lane::Echo => "uniform echo",
        }
    }

    /// The buffer's binding, in the context's group.
    pub const fn binding(self) -> u32 {
        match self {
            Lane::Steps => crate::bind::STEPS_BINDING,
            Lane::Chazy => crate::bind::CHAZY_BINDING,
            Lane::Echo => crate::bind::ECHO_BINDING,
        }
    }

    /// The block's private index, which `shade_at` sets before the walk.
    const fn index(self) -> &'static str {
        match self {
            Lane::Steps => "interval_steps_sample",
            Lane::Chazy => "chazy_index",
            Lane::Echo => "uniform_echo_sample",
        }
    }

    /// The bytes bound where the lane is not known, one element, as a storage binding holds at least, or the table empty:
    /// every sample then reads as not known.
    fn unknown(self) -> Vec<u8> {
        match self {
            Lane::Steps => crate::interval_steps::ABSENT.to_le_bytes().to_vec(),
            Lane::Chazy => crate::chazy_lane::none(),
            Lane::Echo => crate::uniform_echo::none(),
        }
    }

    /// Whether the node code `text` calls any of [`Lane::read_fns`].
    pub fn reads(self, text: &str) -> bool {
        self.read_fns().iter().any(|f| {
            text.split(f)
                .skip(1)
                .any(|after| after.trim_start().starts_with('('))
        })
    }

    /// Whether the assembled `source` binds the lane.
    pub fn binds(self, source: &str) -> bool {
        source.contains(self.block())
    }

    /// The lane's buffer holding `bytes`, or that it is not known. Written by the queue: a browser refuses a second buffer
    /// mapped at creation.
    pub fn buffer(
        self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: Option<&[u8]>,
    ) -> wgpu::Buffer {
        let unknown = self.unknown();
        let contents = bytes.filter(|b| !b.is_empty()).unwrap_or(&unknown);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(self.label()),
            size: contents.len() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, contents);
        buffer
    }
}

/// The blocks of the lanes any of `nodes` reads, and what `shade_at` runs before the walk for them; both empty where
/// none is read.
pub(crate) fn placed<'a>(nodes: impl Iterator<Item = &'a str> + Clone) -> (String, String) {
    let (mut blocks, mut set) = (String::new(), String::new());
    for lane in Lane::ALL {
        if nodes.clone().any(|text| lane.reads(text)) {
            blocks.push_str(lane.block());
            set.push_str(&format!("    {} = i;\n", lane.index()));
        }
    }
    (blocks, set)
}
