/**
 * Proposal form building blocks. Split by meaning (#209): types and base fields in
 * ProposalBase, fee inputs in ProposalFeeFields, the live assessment in ProposalFeeResult and
 * the contract clauses in ProposalClauseFields. Re-exported here so callers keep one import.
 */
export * from './ProposalBase';
export { ClauseFields } from './ProposalClauseFields';
export { FeeFields, type Reference, ReferenceFields } from './ProposalFeeFields';
export { FeeResult, LiveFees } from './ProposalFeeResult';
