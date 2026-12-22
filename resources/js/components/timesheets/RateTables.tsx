import { money } from '../finance/part-b/money';
import { Avatar, Badge, Button, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import { type Band, type Member, withoutRate } from './rates';

const NAME = 'px-4 py-2.5 text-left align-middle font-medium';

function ActionsHeader() {
    return (
        <TableHeaderCell>
            <span className="sr-only">Ações</span>
        </TableHeaderCell>
    );
}

type MemberRowProps = { member: Member; band?: string; onChange: () => void };

function MemberRow({ member, band, onChange }: MemberRowProps) {
    const { name, default_hourly_rate_cents: cents } = member;
    return (
        <TableRow>
            <th scope="row" className={NAME}>
                <span className="flex items-center gap-3">
                    <Avatar name={name} size="md" />
                    {name}
                </span>
            </th>
            <TableCell className="text-foreground-muted">{band}</TableCell>
            <TableCell className="text-right font-medium whitespace-nowrap tabular-nums">
                {cents ? money(cents) : <Badge tone="warning">Sem tarifa</Badge>}
            </TableCell>
            <TableCell className="py-2 text-right">
                <Button size="sm" variant="ghost" aria-label={`Alterar tarifa de ${name}`} onClick={onChange}>
                    Alterar
                </Button>
            </TableCell>
        </TableRow>
    );
}

type MembersProps = { members: Member[]; bands: Band[]; onChange: (member: Member) => void };

/** Who charges what: the rate of a person holds wherever the case has none of its own. */
export function MembersTable({ members, bands, onChange }: MembersProps) {
    const nameOf = new Map(bands.map(({ id, name }) => [id, name]));
    return (
        <div className="space-y-3">
            <Table caption="Faixa e tarifa por hora de cada pessoa" captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>Pessoa</TableHeaderCell>
                        <TableHeaderCell>Faixa</TableHeaderCell>
                        <TableHeaderCell className="text-right">Tarifa por hora</TableHeaderCell>
                        <ActionsHeader />
                    </tr>
                </TableHead>
                <TableBody>
                    {members.map((member) => (
                        <MemberRow
                            key={member.id}
                            member={member}
                            band={nameOf.get(member.rate_band_id)}
                            onChange={() => onChange(member)}
                        />
                    ))}
                </TableBody>
            </Table>
            {members.some(withoutRate) && (
                <p className="text-xs text-foreground-muted">
                    Sem uma tarifa, da pessoa ou do processo, as horas não podem ser aprovadas.
                </p>
            )}
        </div>
    );
}

type BandsProps = { bands: Band[]; members: Member[]; onRename: (band: Band) => void };

export function BandsTable({ bands, members, onRename }: BandsProps) {
    const peopleIn = (band: Band) => members.filter(({ rate_band_id: id }) => id === band.id).length;
    return (
        <Table caption="Faixas de atuação e quantas pessoas estão em cada uma" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Faixa</TableHeaderCell>
                    <TableHeaderCell>Código</TableHeaderCell>
                    <TableHeaderCell className="text-right">Pessoas</TableHeaderCell>
                    <ActionsHeader />
                </tr>
            </TableHead>
            <TableBody>
                {bands.map((band) => (
                    <TableRow key={band.id}>
                        <th scope="row" className={NAME}>
                            {band.name}
                        </th>
                        <TableCell className="font-mono text-xs text-foreground-muted">{band.code}</TableCell>
                        <TableCell className="text-right tabular-nums">{peopleIn(band)}</TableCell>
                        <TableCell className="py-2 text-right">
                            <Button
                                size="sm"
                                variant="ghost"
                                aria-label={`Renomear faixa ${band.name}`}
                                onClick={() => onRename(band)}
                            >
                                Renomear
                            </Button>
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
