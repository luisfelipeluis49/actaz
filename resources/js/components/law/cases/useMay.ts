import { usePage } from '@inertiajs/react';

/** Whether the person's profile has a permission, to offer only links that open. The server checks every request. */
export function useMay(permission: string): boolean {
    const { auth } = usePage<{ auth?: { permissions?: string[] } }>().props;
    return auth?.permissions?.includes(permission) ?? false;
}
