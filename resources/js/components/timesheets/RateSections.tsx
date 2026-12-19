import { Form, Link } from '@inertiajs/react';

import {
    Button,
    Card,
    CardDescription,
    CardTitle,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../ui';
import { tallControl } from './EntryForms';

export type Band = { id: number; code: string; name: string };
export type Member = { id: number; name: string; default_hourly_rate_cents: string | null; rate_band_id: number };
export type RateCase = { id: number; title: string };

function BandRow({ band }: { band: Band }) {
    return (
        <TableRow>
            <TableCell className="font-mono">{band.code}</TableCell>
            <TableCell colSpan={2}>
                <Form
                    action="/erp/horas/tarifas/faixas"
                    method="post"
                    aria-label={`Renomear faixa ${band.name}`}
                    className="flex flex-wrap items-end gap-3"
                >
                    <input type="hidden" name="rate_band_id" value={band.id} />
                    <FormField label="Nome da faixa" className="min-w-48 flex-1">
                        <Input name="name" defaultValue={band.name} maxLength={100} required className={tallControl} />
                    </FormField>
                    <Button type="submit" size="lg">
                        Salvar nome
                    </Button>
                </Form>
            </TableCell>
        </TableRow>
    );
}

function NewBandForm() {
    return (
        <Form
            action="/erp/horas/tarifas/faixas"
            method="post"
            aria-label="Criar faixa de atuação"
            className="grid gap-3 sm:grid-cols-[1fr_2fr_auto] sm:items-end"
        >
            <FormField label="Código" hint="Use letras minúsculas, números e sublinhado.">
                <Input name="code" maxLength={48} pattern="[a-z0-9_]+" required className={tallControl} />
            </FormField>
            <FormField label="Nome da faixa">
                <Input name="name" maxLength={100} required className={tallControl} />
            </FormField>
            <Button type="submit" size="lg">
                Adicionar faixa
            </Button>
        </Form>
    );
}

export function BandsSection({ bands }: { bands: Band[] }) {
    return (
        <Card as="section" aria-labelledby="bands-heading" className="space-y-4 p-5">
            <div>
                <CardTitle as="h2" id="bands-heading">
                    Faixas de atuação
                </CardTitle>
                <CardDescription>
                    Os códigos permanecem estáveis para preservar o histórico de aprovações.
                </CardDescription>
            </div>
            <Table caption="Nomes das faixas de atuação" captionHidden className="min-w-[440px]">
                <TableHead>
                    <tr>
                        <TableHeaderCell>Código</TableHeaderCell>
                        <TableHeaderCell>Nome</TableHeaderCell>
                        <TableHeaderCell>Ação</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {bands.map((band) => (
                        <BandRow key={band.id} band={band} />
                    ))}
                </TableBody>
            </Table>
            <NewBandForm />
        </Card>
    );
}

function MemberRow({ member, bands }: { member: Member; bands: Band[] }) {
    return (
        <TableRow>
            <TableCell>{member.name}</TableCell>
            <TableCell>
                <Form
                    action="/erp/horas/tarifas/membros"
                    method="post"
                    aria-label={`Atualizar faixa e tarifa de ${member.name}`}
                    className="flex flex-wrap items-end gap-3"
                >
                    <input type="hidden" name="membership_id" value={member.id} />
                    <FormField label="Faixa">
                        <Select
                            name="rate_band_id"
                            defaultValue={member.rate_band_id}
                            className={tallControl}
                            options={bands.map((band) => ({ value: String(band.id), label: band.name }))}
                        />
                    </FormField>
                    <FormField label="Centavos por hora">
                        <Input
                            name="hourly_rate_cents"
                            defaultValue={member.default_hourly_rate_cents ?? ''}
                            inputMode="numeric"
                            className={`${tallControl} w-48`}
                        />
                    </FormField>
                    <Button type="submit" size="lg">
                        Salvar
                    </Button>
                </Form>
            </TableCell>
        </TableRow>
    );
}

export function MembersSection({ members, bands }: { members: Member[]; bands: Band[] }) {
    return (
        <section aria-labelledby="members-heading" className="space-y-4">
            <h2 id="members-heading" className="font-serif text-xl text-foreground">
                Faixa e tarifa padrão por integrante
            </h2>
            <Table caption="Faixa e tarifa horária padrão de cada integrante" captionHidden className="min-w-[620px]">
                <TableHead>
                    <tr>
                        <TableHeaderCell>Integrante</TableHeaderCell>
                        <TableHeaderCell>Faixa e tarifa padrão (centavos por hora)</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {members.map((member) => (
                        <MemberRow key={member.id} member={member} bands={bands} />
                    ))}
                </TableBody>
            </Table>
        </section>
    );
}

export function CasesSection({ cases }: { cases: RateCase[] }) {
    return (
        <Card as="section" aria-labelledby="cases-heading" className="p-5">
            <CardTitle as="h2" id="cases-heading">
                Configuração de cobrança por processo
            </CardTitle>
            {cases.length ? (
                <ul className="mt-3 divide-y divide-border">
                    {cases.map((legalCase) => (
                        <li key={legalCase.id} className="py-2">
                            <Link
                                className="ax-focus-ring rounded-control text-primary underline"
                                href={`/erp/horas/processos/${legalCase.id}/configuracao`}
                            >
                                {legalCase.title}
                            </Link>
                        </li>
                    ))}
                </ul>
            ) : (
                <p className="mt-2 text-sm text-foreground-muted">Nenhum processo visível para configurar.</p>
            )}
        </Card>
    );
}
