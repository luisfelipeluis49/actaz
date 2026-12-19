import { Link } from '@inertiajs/react';

import { DEMO_HREF } from '../../components/marketing/content';
import { COMPARISON, PLANS_FAQ, PLANS_NOTICE, type Tier, TIERS } from '../../components/marketing/plans';
import { Container, CtaBand, FaqSection, PageIntro, SectionHeading } from '../../components/marketing/sections';
import {
    Badge,
    buttonClasses,
    Card,
    CardContent,
    CardFooter,
    CardHeader,
    CardTitle,
    cn,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../components/ui';
import MarketingLayout from '../../layouts/MarketingLayout';

function TierCard({ tier }: { tier: Tier }) {
    return (
        <Card as="article" className={cn('flex flex-col', tier.featured && 'border-accent ring-1 ring-accent')}>
            <CardHeader>
                {tier.featured && (
                    <Badge tone="gold" className="w-fit">
                        Mais completo para equipes
                    </Badge>
                )}
                <CardTitle as="h3" className="text-3xl">
                    {tier.name}
                </CardTitle>
                <p className="text-sm text-foreground-muted">{tier.audience}</p>
            </CardHeader>
            <CardContent className="flex flex-1 flex-col gap-4">
                <p className="font-serif text-4xl text-foreground">{tier.price}</p>
                <ul className="flex flex-col gap-2 text-sm text-foreground">
                    {tier.highlights.map((item) => (
                        <li key={item} className="border-l-2 border-accent pl-3">
                            {item}
                        </li>
                    ))}
                </ul>
            </CardContent>
            <CardFooter>
                <Link
                    href={DEMO_HREF}
                    className={buttonClasses(tier.featured ? 'primary' : 'secondary', 'md', 'w-full')}
                >
                    Pedir proposta <span className="sr-only">do plano {tier.name}</span>
                </Link>
            </CardFooter>
        </Card>
    );
}

function ComparisonTable() {
    return (
        <Table caption="Comparativo de módulos por plano (referência)">
            <TableHead>
                <TableRow>
                    <TableHeaderCell>Recurso</TableHeaderCell>
                    {TIERS.map((tier) => (
                        <TableHeaderCell key={tier.id}>{tier.name}</TableHeaderCell>
                    ))}
                </TableRow>
            </TableHead>
            <TableBody>
                {COMPARISON.map((row) => (
                    <TableRow key={row.feature}>
                        <TableHeaderCell
                            scope="row"
                            className="text-sm! font-medium tracking-normal! normal-case! text-foreground"
                        >
                            {row.feature}
                        </TableHeaderCell>
                        {row.values.map((value, index) => (
                            <TableCell key={TIERS[index].id}>{value}</TableCell>
                        ))}
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** /planos: placeholder tiers, all "sob consulta" until real pricing is approved (#210). */
export default function Planos() {
    return (
        <MarketingLayout faqs={PLANS_FAQ}>
            <PageIntro eyebrow="Planos" title="Planos sob medida para o seu escritório" lead={PLANS_NOTICE} />
            <Container className="flex flex-col gap-16 pb-4">
                <section aria-labelledby="planos-lista" className="flex flex-col gap-6">
                    <h2 id="planos-lista" className="sr-only">
                        Planos de referência
                    </h2>
                    <div className="grid gap-6 lg:grid-cols-3">
                        {TIERS.map((tier) => (
                            <TierCard key={tier.id} tier={tier} />
                        ))}
                    </div>
                </section>
                <section aria-labelledby="comparativo" className="flex flex-col gap-6">
                    <SectionHeading
                        id="comparativo"
                        eyebrow="Comparativo"
                        title="O que cada plano inclui"
                        lead="Escopo de referência, sujeito a ajustes na proposta comercial."
                    />
                    <ComparisonTable />
                </section>
            </Container>
            <FaqSection items={PLANS_FAQ} />
            <CtaBand />
        </MarketingLayout>
    );
}
