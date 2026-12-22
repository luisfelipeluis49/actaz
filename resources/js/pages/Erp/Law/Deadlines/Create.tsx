import { Head, Link } from '@inertiajs/react';
import { useRef } from 'react';

import { CountsFrom, WhatItIs, WhoCares } from '../../../../components/deadlines/create/CreateFields';
import type { CaseOption, CourtOption, MemberOption } from '../../../../components/deadlines/create/options';
import { PreviewPanel } from '../../../../components/deadlines/create/PreviewPanel';
import {
    type DeadlineCreateForm,
    useDeadlineCreateForm,
} from '../../../../components/deadlines/create/useDeadlineCreateForm';
import { Refusal, useFocusOnError } from '../../../../components/deadlines/FormDialog';
import { Button, buttonClasses } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    cases: CaseOption[];
    members: MemberOption[];
    courts: CourtOption[];
}

function CreateForm({ f, cases, members, courts }: Omit<Props, 'firm'> & { f: DeadlineCreateForm }) {
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, f.form);
    return (
        <form
            ref={ref}
            onSubmit={f.submit}
            noValidate
            data-surface="solid"
            className="rounded-card border border-border bg-surface text-foreground shadow-elev-1"
        >
            <WhatItIs f={f} cases={cases} />
            <CountsFrom f={f} courts={courts} />
            <WhoCares f={f} members={members} />
            <div className="flex flex-wrap items-center justify-end gap-2 rounded-b-card border-t border-border bg-surface-subtle/60 px-5 py-4 sm:px-6">
                <Refusal form={f.form} />
                <Link href="/erp/juridico/prazos" className={buttonClasses('secondary')}>
                    Cancelar
                </Link>
                <Button type="submit" loading={f.form.processing}>
                    Salvar prazo
                </Button>
            </div>
        </form>
    );
}

export default function DeadlinesCreate({ firm, cases, members, courts }: Props) {
    const f = useDeadlineCreateForm(cases);
    return (
        <ErpLayout firmName={firm.name} title="Novo prazo" description="O cálculo aparece enquanto você preenche.">
            <Head title="Novo prazo — ActaZ" />
            <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_24rem] 2xl:grid-cols-[minmax(0,1fr)_28rem]">
                <CreateForm f={f} cases={cases} members={members} courts={courts} />
                <PreviewPanel {...f.live} missing={f.missing} />
            </div>
        </ErpLayout>
    );
}
