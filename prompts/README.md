# Operator prompts

Copy the body below the heading of the prompt you want. The files are
versioned templates. Editing one leaves any active harness goal unchanged.

## Development session

Set [Goal](goal.md) once for the full rewrite. Use `/goal resume` when
the harness has that goal available. Otherwise supply Goal again.

## Independent review session

1. Pause the development session at a safe point. Check that no writer or
   build is changing the reviewed tree or image.
2. Start a fresh session without an active development goal. Paste
   [Audit](audit.md). It reviews five engineering commits by default.
   To change the scope, append a commit range, subsystem or dependency ID.
3. Read the report. If repairs are warranted, paste [Recovery](recovery.md)
   **in that same review session**. It uses the report above, rechecks the
   evidence and continues development after repair. Keep the first session
   paused while this one writes.
4. If no repairs are needed, return to the development session. If the
   review session will take over permanently, set or resume the persistent
   goal there when appropriate. Recovery alone cannot set harness state.

If switching sessions between audit and recovery is unavoidable, include
the audit snapshot, finding IDs and evidence with Recovery.

Git tracks this directory. Keep credentials and private data elsewhere.
