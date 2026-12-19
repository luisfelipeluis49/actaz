import { Head } from '@inertiajs/react';
import { ptBR } from '../../i18n/pt-BR';
import { Badge, Card, CardTitle } from '../../components/ui';
import ErpLayout from '../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    area: string;
    slug: string;
    title: string;
    description: string;
}

export default function ModulePlaceholder({ firm, area, title, description }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={title}>
            <Head title={`${title} — ActaZ`} />
            <Card className="max-w-2xl border-dashed p-10">
                <Badge className="uppercase">
                    {area} • {ptBR.emptyState.badge}
                </Badge>
                <CardTitle as="h2" className="mt-4">
                    {title}
                </CardTitle>
                <p className="mt-2 text-sm text-foreground-muted">{description}</p>
                <p className="mt-4 text-xs text-foreground-muted">{ptBR.emptyState.hint}</p>
            </Card>
        </ErpLayout>
    );
}
