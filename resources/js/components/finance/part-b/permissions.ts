import { usePage } from '@inertiajs/react';

type AuthProps = { auth?: { permissions?: string[]; is_administrator?: boolean } };

/** What the person may do with money: record it, or only see it. */
export function useFinanceAccess() {
    const { auth } = usePage<AuthProps>().props;
    return {
        canView: auth?.permissions?.includes('finance.view') ?? false,
        canManage: auth?.permissions?.includes('finance.manage') ?? false,
        isAdministrator: auth?.is_administrator ?? false,
    };
}
