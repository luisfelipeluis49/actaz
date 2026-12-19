import { Badge, Button, Card, CardContent, CardFooter, CardHeader, cn } from '../ui';

/** Card title as a styled paragraph: the cards are illustrations and must not break heading order. */
function PreviewTitle({ children }: { children: string }) {
    return <p className="font-serif text-xl leading-tight text-foreground">{children}</p>;
}

/**
 * Floating product previews over the hero, built from real M8 primitives with synthetic data.
 * Example: contestação (15 dias úteis) published on 02/03/2027 (DJEN availability 01/03/2027);
 * counting starts on the next business day, 03/03/2027 (Art. 224 §3 CPC), and the 15th business
 * day is 23/03/2027 (no national holiday in that span; Good Friday 2027 is 26/03).
 */
const rows = [
    ['Disponibilização (DJEN)', '01/03/2027'],
    ['Publicação', '02/03/2027'],
    ['Início da contagem', '03/03/2027'],
];

export function DeadlineCard({ className }: { className?: string }) {
    return (
        <Card surface="glass" className={cn('w-full max-w-sm', className)}>
            <CardHeader>
                <div className="flex items-center justify-between gap-3">
                    <p className="text-xs font-semibold tracking-[0.14em] text-foreground-muted uppercase">
                        Prazo processual
                    </p>
                    <Badge tone="gold">Art. 219 CPC</Badge>
                </div>
                <PreviewTitle>Contestação · 15 dias úteis</PreviewTitle>
            </CardHeader>
            <CardContent className="flex flex-col gap-2 text-sm">
                <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1.5">
                    {rows.map(([label, value]) => (
                        <div key={label} className="contents">
                            <dt className="text-foreground-muted">{label}</dt>
                            <dd className="text-right text-foreground tabular-nums">{value}</dd>
                        </div>
                    ))}
                    <dt className="font-semibold text-foreground">Prazo fatal</dt>
                    <dd className="text-right font-semibold text-foreground tabular-nums">23/03/2027</dd>
                </dl>
            </CardContent>
            <CardFooter className="text-xs text-foreground-muted">Motor determinístico · dados fictícios</CardFooter>
        </Card>
    );
}

export function PublicationCard({ className }: { className?: string }) {
    return (
        <Card surface="glass" className={cn('w-full max-w-sm', className)}>
            <CardHeader>
                <div className="flex items-center justify-between gap-3">
                    <p className="text-xs font-semibold tracking-[0.14em] text-foreground-muted uppercase">
                        Publicação · DJEN
                    </p>
                    <Badge tone="info" dot>
                        Em triagem
                    </Badge>
                </div>
                <PreviewTitle>Intimação para contestar</PreviewTitle>
            </CardHeader>
            <CardContent className="flex items-center justify-between gap-3 text-sm">
                <span className="text-foreground-muted tabular-nums">0001234-56.2027.8.26.0100</span>
                <Button size="sm" variant="secondary" tabIndex={-1} aria-hidden="true">
                    Revisar
                </Button>
            </CardContent>
        </Card>
    );
}

export function SealedCaseCard({ className }: { className?: string }) {
    return (
        <Card surface="glass" className={cn('w-full max-w-xs', className)}>
            <CardContent className="flex flex-col gap-2 py-4">
                <Badge tone="warning" dot className="w-fit">
                    Segredo de justiça
                </Badge>
                <p className="text-sm text-foreground">
                    Art. 189 CPC: dados criptografados, acesso restrito e registrado.
                </p>
            </CardContent>
        </Card>
    );
}
