//! Checkpoint utilities for [`Snapshot`](crate::prelude::Snapshot)s
//! that can be quickly rolled through.

mod ext;
mod state;

use bevy::reflect::CreateTypeData;

pub use self::{
    ext::WorldCheckpointExt,
    state::Checkpoints,
};

/// Register this [`TypeData`](bevy::reflect::TypeData) to prevent inclusion in [`Checkpoints`].
#[derive(Clone)]
pub struct ReflectIgnoreCheckpoint;

impl<T> CreateTypeData<T> for ReflectIgnoreCheckpoint {
    fn create_type_data(_input: ()) -> Self {
        Self
    }
}
