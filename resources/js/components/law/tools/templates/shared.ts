import { router } from '@inertiajs/react';

export interface ClauseRow {
    id: number;
    category: string;
    title: string;
    tags: string;
    applies_to: string | null;
    active: boolean;
    revision: number;
    body: string | null;
    version_number: number | null;
    starter: boolean;
}

export interface TemplateVersionRow {
    id: number;
    version_number: number;
    published: boolean;
    change_note: string | null;
}

export interface TemplateRow {
    id: number;
    name: string;
    document_type: string;
    restricted: boolean;
    revision: number;
    published_version_id: number | null;
    source: string | null;
    versions: TemplateVersionRow[];
    starter: boolean;
}

export function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

export function send(url: string, data: Record<string, string | number | boolean | null>) {
    router.post(url, data, {
        preserveScroll: true,
        headers: { 'X-XSRF-TOKEN': xsrfToken() },
    });
}

export const newItemFormClass =
    'mt-6 space-y-3 rounded-card border border-dashed border-border-strong bg-surface-subtle p-4';
