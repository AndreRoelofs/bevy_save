#![expect(unexpected_cfgs)]

use bevy::{
    ecs::{
        change_detection::{
            CheckChangeTicks,
            Tick,
        },
        schedule::InternedSystemSet,
        system::{
            RunSystemError,
            SystemAccess,
            SystemStateFlags,
        },
        world::{
            DeferredWorld,
            unsafe_world_cell::UnsafeWorldCell,
        },
    },
    prelude::*,
    utils::prelude::DebugName,
};
use variadics_please::all_tuples;

use crate::prelude::*;

/// A [`Flow`] is a collection of chained systems where input is passed from
/// system to system, modified by each one.
pub struct Flow<F> {
    systems: Vec<FlowSystem<F>>,
    readonly: Option<bool>,
    name: DebugName,
}

impl<F> Default for Flow<F> {
    fn default() -> Self {
        Self {
            systems: Vec::new(),
            readonly: None,
            name: DebugName::borrowed("Flow[]"),
        }
    }
}

impl<F> Flow<F>
where
    F: 'static,
{
    /// Create a new, empty [`Flow`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a new [`Flow`] from a single boxed system
    pub fn from_boxed_system(system: FlowSystem<F>) -> Self {
        let mut flow = Self::new();
        flow.push(system);
        flow
    }

    fn update(&mut self) {
        self.readonly = None;

        self.name = DebugName::owned(format!(
            "Flow[{}]",
            self.systems
                .iter()
                .map(|s| s.name().to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }

    /// Add a boxed [`System`] to the [`Flow`]
    pub fn push(&mut self, system: FlowSystem<F>) {
        self.systems.push(system);
        self.update();
    }

    /// Extend the [`Flow`]'s systems with the contents of the iterator
    pub fn extend(&mut self, systems: impl IntoIterator<Item = FlowSystem<F>>) {
        self.systems.extend(systems);
        self.update();
    }

    /// Merge the other [`Flow`]'s systems into this [`Flow`]
    pub fn merge(&mut self, flow: Self) {
        self.extend(flow.systems);
    }

    /// Whether or not the [`Flow`] is read-only
    ///
    /// Returns `None` if the system has not been initialized yet
    pub fn is_readonly(&self) -> Option<bool> {
        self.readonly
    }
}

impl<F> System for Flow<F>
where
    F: 'static,
{
    type In = In<F>;
    type Out = F;

    fn name(&self) -> DebugName {
        self.name.clone()
    }

    fn flags(&self) -> SystemStateFlags {
        self.systems
            .iter()
            .fold(SystemStateFlags::empty(), |flags, s| flags | s.flags())
    }

    unsafe fn run_unsafe(
        &mut self,
        input: SystemIn<'_, Self>,
        world: UnsafeWorldCell,
    ) -> Result<Self::Out, RunSystemError> {
        // SAFETY: Delegate to each contained system
        unsafe {
            self.systems
                .iter_mut()
                .try_fold(input, |last, system| system.run_unsafe(last, world))
        }
    }

    #[cfg(feature = "hotpatching")]
    fn refresh_hotpatch(&mut self) {
        self.systems.iter_mut().for_each(|s| s.refresh_hotpatch());
    }

    fn apply_deferred(&mut self, world: &mut World) {
        self.systems
            .iter_mut()
            .for_each(|s| s.apply_deferred(world));
    }

    fn queue_deferred(&mut self, mut world: DeferredWorld) {
        self.systems
            .iter_mut()
            .for_each(|s| s.queue_deferred(world.reborrow()));
    }

    fn initialize(&mut self, world: &mut World) -> SystemAccess {
        let mut access = SystemAccess::None;

        for system in &mut self.systems {
            access.extend(system.initialize(world));
        }

        self.readonly = Some(match &access {
            SystemAccess::None => true,
            SystemAccess::Shared(set) => !set.combined_access().has_any_write(),
            SystemAccess::Exclusive => false,
        });

        access
    }

    fn check_change_tick(&mut self, check: CheckChangeTicks) {
        self.systems
            .iter_mut()
            .for_each(|s| s.check_change_tick(check));
    }

    fn default_system_sets(&self) -> Vec<InternedSystemSet> {
        self.systems
            .iter()
            .flat_map(|s| s.default_system_sets())
            .collect()
    }

    fn get_last_run(&self) -> Tick {
        self.systems
            .first()
            .map(|s| s.get_last_run())
            .unwrap_or_default()
    }

    fn set_last_run(&mut self, last_run: Tick) {
        self.systems
            .iter_mut()
            .for_each(|s| s.set_last_run(last_run));
    }
}

mod marker {
    pub struct IsSystem;
    pub struct IsTuple;
}

/// Types that can convert into [`Flow`].
///
/// This trait is implemented for “systems” (functions whose arguments all
/// implement `SystemParam`), or tuples thereof.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not describe a valid flow",
    label = "invalid flow",
    note = r#"
every system needs `In<{F}>` as the first parameter and `{F}` as the return type
read-only flows must have read-only systems (no Query<&mut T>, ResMut<T>)
"#
)]
pub trait IntoFlowSystems<F: 'static, Marker>: Sized {
    /// Convert into [`Flow`] system.
    fn into_flow_systems(self) -> Flow<F>;
}

impl<F, M, S> IntoFlowSystems<F, (marker::IsSystem, M)> for S
where
    F: 'static,
    S: IntoSystem<In<F>, F, M>,
{
    fn into_flow_systems(self) -> Flow<F> {
        Flow::<F>::from_boxed_system(Box::new(IntoSystem::into_system(self)))
    }
}

macro_rules! impl_into_flow_systems {
    ($(#[$meta:meta])* $(($S:ident, $M:ident)),*) => {
        $(#[$meta])*
        #[allow(non_snake_case)]
        #[allow(unused_parens)]
        #[allow(unused_variables)]
        #[allow(unused_mut)]
        impl<F, $($M,)* $($S),*> IntoFlowSystems<F, (marker::IsTuple, $($M),*)> for ($($S,)*)
        where
            F: 'static,
            $($S: IntoFlowSystems<F, $M>),*
        {
            fn into_flow_systems(self) -> Flow<F> {
                let ($($S,)*) = self;
                let mut flow = Flow::new();
                $(flow.merge($S.into_flow_systems());)*
                flow
            }
        }
    };
}

all_tuples!(
    #[doc(fake_variadic)]
    impl_into_flow_systems,
    0,
    15,
    S,
    M
);

#[cfg(test)]
mod test {
    use bevy::prelude::*;

    use crate::flows::systems::IntoFlowSystems;

    #[derive(Default)]
    struct Builder {
        entities: Vec<Entity>,
    }

    #[derive(Resource, Default)]
    struct Extracted(bool);

    fn extract_transforms(In(mut b): In<Builder>, q: Query<Entity, With<Transform>>) -> Builder {
        b.entities.extend(q.iter());
        b
    }

    fn extract_vis(In(mut b): In<Builder>, q: Query<Entity, With<Visibility>>) -> Builder {
        b.entities.extend(q.iter());
        b
    }

    fn do_commands(In(b): In<Builder>, mut c: Commands) -> Builder {
        c.spawn_empty();
        b
    }

    fn update_resource(In(b): In<Builder>, mut res: ResMut<Extracted>) -> Builder {
        res.0 = true;
        b
    }

    #[test]
    fn test_flow_into_systems() {
        let mut flow_read = (extract_transforms, extract_vis).into_flow_systems();
        let mut flow_cmds = (extract_transforms, extract_vis, do_commands).into_flow_systems();
        let mut flow_write = (extract_transforms, extract_vis, update_resource).into_flow_systems();

        let mut app = App::new();

        app.init_resource::<Extracted>();

        let world = app.world_mut();

        world.spawn(Transform::default());
        world.spawn(Transform::default());
        world.spawn(Transform::default());
        world.spawn((Transform::default(), Visibility::default()));

        flow_read.initialize(world);
        flow_cmds.initialize(world);
        flow_write.initialize(world);

        assert_eq!(flow_read.is_readonly(), Some(true));
        assert_eq!(flow_cmds.is_readonly(), Some(true));
        assert_eq!(flow_write.is_readonly(), Some(false));

        let out = flow_read
            .run(Builder::default(), world)
            .expect("Failed to run flow");

        assert_eq!(out.entities.len(), 5);
    }
}
