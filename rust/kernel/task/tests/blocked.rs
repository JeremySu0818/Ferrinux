// SPDX-License-Identifier: GPL-2.0-only
use rcu::gp::{gp_state, rcu_data_cpus, rcu_data_this_cpu};

#[test]
fn linked_neighbors_and_remote_qs() {
    task::boot_task_pool(2);
    {
        let t = task::task_mut(0);
        assert!(std::panic::catch_unwind(|| task::current().pid).is_err());
        assert_eq!(t.pid, 0);
    }
    {
        let mut g = gp_state();
        assert!(std::panic::catch_unwind(|| gp_state().gp_in_progress()).is_err());
        g.reset_scenario();
        g.boot_gp(2);
        let mut cpus = rcu_data_cpus();
        assert!(std::panic::catch_unwind(|| rcu_data_this_cpu().beenonline).is_err());
        for (cpu, rdp) in cpus[..2].iter_mut().enumerate() {
            rdp.grpmask = 1 << cpu;
            rdp.beenonline = true;
            rdp.mynode_is_root = true;
            rdp.cblist.init();
        }
    }
    let mut target = None;
    for i in [0, 1] {
        task::set_current(i);
        task::rcu_read_lock();
    }
    assert!(!task::poll_grace_period(&mut target));
    assert_eq!(gp_state().node.qsmask, 2);
    assert!(gp_state().preempt_blocked_readers_cgp());
    for i in [0, 1] {
        task::set_current(i);
        task::rcu_read_unlock();
        assert!(!task::poll_grace_period(&mut target));
    }
    assert!(!gp_state().preempt_has_tasks());
    {
        let mut g = gp_state();
        let cpu = &mut rcu_data_cpus()[1];
        g.note_gp_changes(cpu);
        g.rcu_qs(cpu);
        g.check_quiescent_state(cpu);
    }
    assert!(task::poll_grace_period(&mut target));
    assert_eq!(gp_state().state.gp_seq, rcu::RCU_SEQ_GP);
}
