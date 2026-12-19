import { Head, Link } from '@inertiajs/react';

import {
    CaseAndTitleFields,
    CourtField,
    NatureFieldset,
    PortalFieldset,
    StfNotice,
    TriggerFields,
} from '../../../../components/deadlines/create/CreateFields';
import type { CaseOption, CourtOption, MemberOption } from '../../../../components/deadlines/create/options';
import {
    type DeadlineCreateForm,
    useDeadlineCreateForm,
} from '../../../../components/deadlines/create/useDeadlineCreateForm';
import {
    AssigneeField,
    DoublingField,
    KindRadios,
    LengthUnitFields,
    PreviewBody,
    SoftOffsetField,
} from '../../../../components/deadlines/DeadlineFields';
import { linkClass } from '../../../../components/deadlines/surface';
import { Button, Card } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    cases: CaseOption[];
    members: MemberOption[];
    courts: CourtOption[];
}

const DOUBLING_HINT =
    'Escolha apenas quando a contagem em dobro se aplicar ao caso; o sistema nunca presume. As hipóteses não se acumulam (o prazo é dobrado uma única vez) e não valem nos Juizados Especiais nem quando a lei fixa prazo próprio.';

function RuleFields({ f, courts }: { f: DeadlineCreateForm; courts: CourtOption[] }) {
    const { data, setData, errors } = f.form;
    return (
        <>
            <LengthUnitFields data={data} errors={errors} required onChange={(key, value) => setData(key, value)} />
            {data.kind === 'procedural' && (
                <DoublingField
                    value={data.doubled_reason}
                    error={errors.doubled_reason}
                    hint={DOUBLING_HINT}
                    onChange={(value) => setData('doubled_reason', value)}
                />
            )}
            {data.kind === 'substantive' && <NatureFieldset f={f} />}
            <div className="grid gap-4 sm:grid-cols-2">
                <CourtField f={f} courts={courts} />
                <SoftOffsetField
                    value={data.soft_offset_days}
                    error={errors.soft_offset_days}
                    onChange={(value) => setData('soft_offset_days', value)}
                />
            </div>
        </>
    );
}

function CreateForm({ f, cases, members, courts }: Omit<Props, 'firm'> & { f: DeadlineCreateForm }) {
    const { data, setData, errors, processing } = f.form;
    return (
        <Card as="div" className="p-6">
            <form onSubmit={f.submit} noValidate className="space-y-5">
                <CaseAndTitleFields f={f} cases={cases} />
                <KindRadios kind={data.kind} error={errors.kind} onChange={f.setKind} />
                <TriggerFields f={f} />
                {f.stf && <StfNotice f={f} />}
                {f.offersPortal && <PortalFieldset f={f} />}
                <RuleFields f={f} courts={courts} />
                <AssigneeField
                    value={data.assignee_id}
                    error={errors.assignee_id}
                    members={members}
                    onChange={(value) => setData('assignee_id', value)}
                />
                <div className="flex items-center gap-3">
                    <Button type="submit" disabled={processing}>
                        Salvar prazo
                    </Button>
                    <Link href="/erp/juridico/prazos" className={linkClass}>
                        Cancelar
                    </Link>
                </div>
            </form>
        </Card>
    );
}

export default function DeadlinesCreate({ firm, cases, members, courts }: Props) {
    const f = useDeadlineCreateForm(cases);
    return (
        <ErpLayout firmName={firm.name} title="Novo prazo">
            <Head title="Novo prazo — ActaZ" />

            <div className="grid gap-8 lg:grid-cols-2">
                <CreateForm f={f} cases={cases} members={members} courts={courts} />
                <Card as="section" aria-labelledby="preview-title" aria-live="polite" className="p-6">
                    <h2 id="preview-title" className="mb-4 font-serif text-xl text-foreground">
                        Prévia do cálculo
                    </h2>
                    <PreviewBody
                        preview={f.preview}
                        idle="Preencha processo, marco inicial, data e duração para ver a memória de cálculo."
                    />
                </Card>
            </div>
        </ErpLayout>
    );
}
