import {
    Badge,
    Button,
    Card,
    CardContent,
    CardFooter,
    CardHeader,
    CardTitle,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../ui';
import type { ProductModule, StepsPreview, TablePreview } from './modules';

/** Decorative action: the preview is an illustration, so its button is not reachable or announced. */
function PreviewAction({ label }: { label: string }) {
    return (
        <Button size="sm" variant="secondary" tabIndex={-1} aria-hidden="true">
            {label}
        </Button>
    );
}

function TablePreviewCard({ preview }: { preview: TablePreview }) {
    return (
        <div className="flex min-w-0 flex-col gap-3">
            <Table caption={preview.caption}>
                <TableHead>
                    <TableRow>
                        {preview.columns.map((column) => (
                            <TableHeaderCell key={column}>{column}</TableHeaderCell>
                        ))}
                    </TableRow>
                </TableHead>
                <TableBody>
                    {preview.rows.map((row) => (
                        <TableRow key={row.cells[0]}>
                            {row.cells.map((cell) => (
                                <TableCell key={cell} className="whitespace-nowrap tabular-nums">
                                    {cell}
                                </TableCell>
                            ))}
                            <TableCell>
                                <Badge tone={row.status.tone}>{row.status.label}</Badge>
                            </TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </Table>
            <div className="flex justify-end">
                <PreviewAction label={preview.action} />
            </div>
        </div>
    );
}

function StepsPreviewCard({ preview }: { preview: StepsPreview }) {
    return (
        <Card className="min-w-0">
            <CardHeader>
                <CardTitle as="h4" className="text-lg">
                    {preview.heading}
                </CardTitle>
            </CardHeader>
            <CardContent>
                <ol className="flex flex-col gap-3">
                    {preview.steps.map((step, index) => (
                        <li
                            key={step.label}
                            className="flex items-start gap-3 rounded-control border border-border p-3"
                        >
                            <span aria-hidden="true" className="font-serif text-xl leading-none text-accent">
                                {index + 1}
                            </span>
                            <div className="flex min-w-0 flex-1 flex-col gap-1">
                                <p className="text-sm font-medium text-foreground">{step.label}</p>
                                <p className="text-xs text-foreground-muted">{step.detail}</p>
                            </div>
                            <Badge tone={step.status.tone}>{step.status.label}</Badge>
                        </li>
                    ))}
                </ol>
            </CardContent>
            <CardFooter className="justify-end">
                <PreviewAction label={preview.action} />
            </CardFooter>
        </Card>
    );
}

/** Live mini-preview of a module, composed from the M8 primitives (always solid surfaces). */
export function ModulePreview({ module }: { module: ProductModule }) {
    const { preview } = module;
    return preview.kind === 'table' ? <TablePreviewCard preview={preview} /> : <StepsPreviewCard preview={preview} />;
}
