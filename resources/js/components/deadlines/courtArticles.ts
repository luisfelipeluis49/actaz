/** The articles a screen names for a procedural deadline: the CLT in a labour court, the CPC in any other (#429). */
export interface CourtArticles {
    businessDays: string;
    recess: string;
}

const LABOUR: CourtArticles = { businessDays: 'Art. 775 CLT', recess: 'Art. 775-A CLT' };
const OTHER: CourtArticles = { businessDays: 'Art. 219 CPC', recess: 'Art. 220 CPC' };

/** The shapes the engine reads (`CourtRef::parse`): `J.TR`, `J.TR/unit` or a whole CNJ number. */
const COURT_CODE = /^([1-9])\.\d{2}(?:\/[A-Za-z0-9-]{1,20})?$/;
const CNJ_NUMBER = /^\d{7}-\d{2}\.\d{4}\.([1-9])\.\d{2}\.\d{4}$/;
/** CNJ segment J = 5: Justiça do Trabalho. */
const LABOUR_SEGMENT = '5';

/** `null` while no court is known. Only its number tells the branch of justice, never a name or other free text. */
export function courtArticles(court: string | null | undefined): CourtArticles | null {
    const code = (court ?? '').trim();
    const segment = (COURT_CODE.exec(code) ?? CNJ_NUMBER.exec(code))?.[1];
    if (!segment) return null;
    return segment === LABOUR_SEGMENT ? LABOUR : OTHER;
}
