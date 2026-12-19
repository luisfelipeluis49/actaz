import { Head, usePage } from '@inertiajs/react';

import { MemoryCreateForm } from '../../../components/law/tools/memory/MemoryCreateForm';
import { MemoryList } from '../../../components/law/tools/memory/MemoryList';
import { MemoryProposals } from '../../../components/law/tools/memory/MemoryProposals';
import type { MemoryRow } from '../../../components/law/tools/memory/types';
import { Notice } from '../../../components/law/tools/Notice';
import { memoryPtBR as t } from '../../../i18n/memory';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    memories: MemoryRow[];
    proposals: MemoryRow[];
    can_manage: boolean;
}

export default function Memory({ firm, memories, proposals, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-5">
                    {status}
                </Notice>
            )}
            <div className="mb-6">
                <p className="max-w-3xl text-sm leading-6 text-foreground-muted">{t.pageDescription}</p>
            </div>
            {can_manage && <MemoryCreateForm />}
            <MemoryProposals proposals={proposals} />
            <MemoryList memories={memories} />
        </ErpLayout>
    );
}
