// SPDX-License-Identifier: GPL-2.0-only
//! Keep the machine in its own test process, as in the task oracle.
mod rcu_fixture;
use buddy::{MIGRATE_UNMOVABLE, ZONE_DMA};
use rcu_fixture::*;
use slub::rcu::{free_slab_deferred, synchronize_rcu};
use slub::sheaf::{new_slab, SlubState};
use slub::slab::{NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};
use slub::{cache::SLAB_TYPESAFE_BY_RCU, slabmem};

#[test]
fn two_preempted_readers_gate_real_slab_and_xarray_reclamation() {
    task::boot_task_pool(2);
    // SAFETY: serialized fresh scenario with no surviving node users.
    unsafe { xarray::xa_env_reset(8) };
    let mut storage = Storage::default();
    let mut model = storage.seeded_model(1024);
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 800)
        .unwrap();
    let mut st = SlubState::new();
    let id = st
        .registry
        .insert(test_cache(SLAB_TYPESAFE_BY_RCU))
        .unwrap();
    let zones = [ZONE_DMA];
    for _ in 0..2 {
        new_slab(
            &mut st,
            &mut model,
            &zones,
            id,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        )
        .unwrap()
        .unwrap();
    }
    let xa = xarray::XArray::new();
    let entry = xarray::xa_mk_value(19);
    // SAFETY: one live tree in the rebuilt cache, serialized until callbacks finish.
    unsafe {
        assert_eq!(xarray::xa_store(&xa, 64, entry, xarray::GFP_KERNEL), 0);
    }
    for i in [1, 0] {
        task::set_current(i);
        xarray::rcu_read_lock();
        assert_eq!(task::current().rcu_read_lock_nesting, 1);
        assert_eq!(unsafe { xarray::xa_load(&xa, 64) }, entry);
        assert_eq!(task::current().rcu_read_lock_nesting, 1);
    }
    assert_eq!(unsafe { xarray::xa_erase(&xa, 64) }, entry);
    free_slab_deferred(&mut st, &mut model, id, 800).unwrap();
    let wait = |s: &mut SlubState, m: &mut Model| synchronize_rcu(s, m, &zones);
    assert_eq!(
        wait(&mut st, &mut model),
        Err(slub::slab::SlabError::RcuGracePending)
    );
    assert!(slabmem::is_slab(&model, 800));
    assert_eq!(st.rcu.completed_gp, 0);
    assert!(rcu::gp::gp_state().preempt_blocked_readers_cgp());
    free_slab_deferred(&mut st, &mut model, id, 801).unwrap();
    xarray::rcu_read_unlock();
    assert_eq!(
        wait(&mut st, &mut model),
        Err(slub::slab::SlabError::RcuGracePending)
    );
    assert_eq!(xarray::node_cache().n_free, 0);
    task::set_current(1);
    task::rcu_read_unlock();
    assert_eq!(wait(&mut st, &mut model), Ok(1));
    assert!(!slabmem::is_slab(&model, 800));
    assert!(slabmem::is_slab(&model, 801));
    assert_eq!(wait(&mut st, &mut model), Ok(1));
    assert!(!slabmem::is_slab(&model, 801));
    rcu::gp::gp_state().rcu_core(&mut rcu::gp::rcu_data_this_cpu(), &mut *task::current());
    {
        let cache = xarray::node_cache();
        assert!(cache.n_alloc > 0);
        assert_eq!(cache.n_alloc, cache.n_free);
    }
    // A callback queued during a blocked, initially empty wait needs
    // the following GP. Completing the first without dispatch is progress.
    task::rcu_read_lock();
    assert_eq!(
        wait(&mut st, &mut model),
        Err(slub::slab::SlabError::RcuGracePending)
    );
    let sheaf = st.sheaf_pool.alloc(id, 4).unwrap();
    st.rcu
        .call_rcu(slub::rcu::RcuKind::SheafNoBarn(sheaf, id))
        .unwrap();
    task::rcu_read_unlock();
    let before = st.rcu.n_cbs_invoked;
    slub::rcu::rcu_barrier(&mut st, &mut model, &zones).unwrap();
    assert_eq!(st.rcu.n_cbs_invoked, before + 1);
    assert_eq!(st.rcu.pending_len(), 0);
}
