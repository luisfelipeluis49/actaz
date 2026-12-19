import { router } from '@inertiajs/react';

export interface ExternalDrive {
    id: string;
    name: string;
    drive_type: string;
}

export interface ExternalItem {
    drive_id: string;
    item_id: string;
    name: string;
    path: string;
    is_folder: boolean;
    mime_type: string | null;
    size_bytes: number | null;
    etag: string | null;
    modified_at: string | null;
}

export type ImportOptions = {
    cases: { id: number; label: string }[];
    contacts: { id: number; name: string }[];
    kinds: string[];
};

export function navigateBrowse(params: { drive_id?: string; folder_id?: string; q?: string }) {
    router.get('/erp/juridico/arquivos-externos', params, { preserveState: false });
}
