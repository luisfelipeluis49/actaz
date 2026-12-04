# ADR 0029 — Automatic CRM lead distribution

**Status:** Accepted · **Issue:** #40 · **Related:** ADR 0023, ADR 0024 and CRM legal rule 6

Administrators configure the firm's opt-in setting and each member's areas on the members page. Contact, booking and staff intake accept an optional predefined subject area and store it on the new opportunity. Missing values and chatbot intake use `outro`. The booking's service choice remains separate from the subject area.

With distribution enabled, intake matches the subject area against active Administrator and AutonomousLawyer members of the same firm. If that pool is empty, it checks the `outro` pool. The smallest number of open assigned opportunities wins. Ties go to the earliest automatic assignment timestamp, with NULL first, then the lowest membership ID. If both pools are empty, the opportunity remains unassigned and Administrators receive its follow-up reminders.

Intake holds the existing firm lock for the transaction. Following ADR 0023, intake locks the eligible memberships before inserting the assigned opportunity and copies its assignee to the new follow-ups. It records `opportunity.auto_assigned` with opportunity and membership IDs, pool size and open workload count. The area code was removed so the activity log never reveals a subject area such as criminal. Manual reassignment records `opportunity.reassigned` with the old and new membership IDs and leaves the automatic assignment timestamp alone. The existing eligibility trigger clears assignments after deactivation or a profile change. Supervised membership and named supervisors are tracked in #124.

The migration adds the disabled-by-default firm setting, nullable `firm_user.last_assigned_at` and a firm-scoped membership/area table constrained to the opportunity practice area values. The configuration and membership-area writes are exposed through `PATCH /adm/lead-distribution` and `PATCH /adm/users/{member_id}/practice-areas`.
