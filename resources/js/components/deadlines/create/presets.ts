import { courtArticles } from '../courtArticles';

/** The templates of "Novo prazo". Each article was read in the official text: docs/domain/legal-references.md §8. */
export interface Preset {
    value: string;
    label: string;
    title: string;
    kind: 'procedural' | 'criminal' | 'substantive';
    length: string;
    unit: string;
    /** Where the count starts, when it is never the gazette. */
    trigger?: string;
    /** What the template can't know and the person must check. */
    hint?: string;
}

const civil = (value: string, name: string, length: string, article: string, hint?: string): Preset => ({
    value,
    label: `${name}, ${length} dias úteis (${article})`,
    title: name,
    kind: 'procedural',
    length,
    unit: 'business_days',
    hint,
});

const criminal = (value: string, name: string, length: string, article: string, hint?: string): Preset => ({
    value,
    label: `${name}, ${length} dias (${article})`,
    title: name,
    kind: 'criminal',
    length,
    unit: 'days',
    hint,
});

const SMALL_CLAIMS = 'No Juizado Especial Cível';

const CIVIL = [
    civil(
        'contestacao',
        'Contestação',
        '15',
        'art. 335 CPC',
        'O prazo começa na audiência de conciliação, no pedido de cancelamento dela ou na forma do art. 231 CPC. Confira o marco inicial.',
    ),
    civil('replica', 'Réplica', '15', 'arts. 350 e 351 CPC'),
    civil(
        'apelacao',
        'Apelação',
        '15',
        'art. 1.003, § 5º, CPC',
        `${SMALL_CLAIMS} cabe recurso inominado, em 10 dias úteis (Lei 9.099/1995, arts. 12-A e 42).`,
    ),
    civil(
        'contrarrazoes',
        'Contrarrazões de apelação',
        '15',
        'art. 1.010, § 1º, CPC',
        `${SMALL_CLAIMS}, a resposta ao recurso tem 10 dias úteis (Lei 9.099/1995, arts. 12-A e 42, § 2º).`,
    ),
    civil('agravo_instrumento', 'Agravo de instrumento', '15', 'art. 1.003, § 5º, CPC'),
    civil('embargos_declaracao', 'Embargos de declaração', '5', 'art. 1.023 CPC'),
];

const SMALL_CRIMINAL_CLAIMS = 'No Juizado Especial Criminal';

const CRIMINAL = [
    {
        ...criminal(
            'resposta_acusacao',
            'Resposta à acusação',
            '10',
            'art. 396 CPP',
            'O prazo corre da citação do acusado, não da publicação: informe a data da citação.',
        ),
        trigger: 'manual',
    },
    criminal(
        'apelacao_penal',
        'Apelação',
        '5',
        'art. 593 CPP',
        `As razões têm prazo próprio de 8 dias, ou 3 em contravenção penal (art. 600 CPP). ${SMALL_CRIMINAL_CLAIMS}, a apelação tem 10 dias (Lei 9.099/1995, art. 82, § 1º).`,
    ),
    criminal(
        'embargos_declaracao_penal',
        'Embargos de declaração',
        '2',
        'arts. 382 e 619 CPP',
        `${SMALL_CRIMINAL_CLAIMS}, são 5 dias (Lei 9.099/1995, art. 83, § 1º).`,
    ),
];

/**
 * Common substantive deadlines (#103, I3): both are filed in court, so they take the judicial nature (extended to
 * the next day with court business, Art. 975 §1º CPC); the calculation still shows the original date.
 */
const SUBSTANTIVE: Preset[] = [
    {
        value: 'mandado_de_seguranca',
        label: 'Mandado de segurança, 120 dias',
        title: 'Impetração de mandado de segurança (Lei 12.016/2009, Art. 23)',
        kind: 'substantive',
        length: '120',
        unit: 'days',
    },
    {
        value: 'acao_rescisoria',
        label: 'Ação rescisória, 2 anos',
        title: 'Ajuizamento de ação rescisória (Art. 975 CPC)',
        kind: 'substantive',
        length: '2',
        unit: 'years',
    },
];

export const PRESETS: Preset[] = [...CIVIL, ...CRIMINAL, ...SUBSTANTIVE];

/** A civil template never shows in a criminal count, nor in a labour court, whose appeals are those of the CLT. */
export function presetsFor(kind: string, court: string | null): Preset[] {
    if (kind === 'criminal') return CRIMINAL;
    const labour = courtArticles(court)?.businessDays.includes('CLT') ?? false;
    return labour ? SUBSTANTIVE : [...CIVIL, ...SUBSTANTIVE];
}
