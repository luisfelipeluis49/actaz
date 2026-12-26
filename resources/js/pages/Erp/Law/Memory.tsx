import { Head } from '@inertiajs/react';

import { MemoryCreateForm } from '../../../components/law/tools/memory/MemoryCreateForm';
import { MemoryList } from '../../../components/law/tools/memory/MemoryList';
import { MemoryProposals } from '../../../components/law/tools/memory/MemoryProposals';
import type { MemoryRow } from '../../../components/law/tools/memory/types';
import { memoryPtBR as t } from '../../../i18n/memory';
import ErpLayout from '../../../layouts/ErpLayout';
import FlashToast from '../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    memories: MemoryRow[];
    proposals: MemoryRow[];
    can_manage: boolean;
}

export default function Memory({ firm, memories, proposals, can_manage }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle} description={t.pageDescription}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <FlashToast />
            <div className="space-y-6">
                {can_manage && <MemoryCreateForm />}
                <MemoryProposals proposals={proposals} />
                <MemoryList memories={memories} />
            </div>
        </ErpLayout>
    );
}
