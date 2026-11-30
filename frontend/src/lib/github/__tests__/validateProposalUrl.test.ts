import validationFixture from '../../../../../test-fixtures/proposal-url-validation.json';
import { SGP_REPO, SIMD_REPO } from '../proposalUrl';
import { assertValidProposalUrl, validateProposalUrl } from '../validateProposalUrl';

const SHA = '27bca51e5c0fc34ddbea6904faf86f5098225316';
const VALID_SGP = `https://github.com/${SGP_REPO}/blob/${SHA}/proposals/sgp-0001-solana-constitution.md`;
const MUTABLE_SGP = `https://github.com/${SGP_REPO}/blob/main/proposals/sgp-0001-solana-constitution.md`;

const codes = (issues: { code: string }[]) => issues.map(i => i.code);

describe('validateProposalUrl - accepted', () => {
    it('accepts an SGP proposal link pinned to a commit with no warnings', () => {
        const result = validateProposalUrl(VALID_SGP);
        expect(result.ok).toBe(true);
        expect(result.warnings).toEqual([]);
    });

    it('rejects surrounding whitespace like the program', () => {
        expect(validateProposalUrl(`  ${VALID_SGP}  `).ok).toBe(false);
    });
});

describe('validateProposalUrl - normalization', () => {
    it('returns the exact validated URL as the value to submit', () => {
        expect(validateProposalUrl(VALID_SGP).normalized).toBe(VALID_SGP);
    });

    it('returns the normalized URL from the assert helper', () => {
        expect(assertValidProposalUrl(VALID_SGP, 500)).toBe(VALID_SGP);
    });

    it('preserves invalid input so errors can quote the submitted value', () => {
        expect(validateProposalUrl('  not a url  ').normalized).toBe('  not a url  ');
    });
});

describe('validateProposalUrl - shared program fixture', () => {
    it.each(validationFixture.valid)('accepts $name', ({ url }) => {
        expect(validateProposalUrl(url).ok).toBe(true);
    });

    it.each(validationFixture.invalid)('rejects $name', ({ url }) => {
        expect(validateProposalUrl(url).ok).toBe(false);
    });
});

describe('validateProposalUrl - rejected', () => {
    it.each([
        ['', 'empty'],
        ['   ', 'empty'],
        ['github.com/org/repo', 'not-a-url'],
        [`http://github.com/${SIMD_REPO}/blob/main/proposals/0022-x.md`, 'not-https'],
        ['https://gitlab.com/org/repo/blob/main/proposals/0022-x.md', 'not-github'],
        [`https://github.com/${SGP_REPO}/pull/3`, 'pull-request'],
        [`https://github.com/${SGP_REPO}/pull/3/files`, 'pull-request'],
        ['https://github.com/org/repo/tree/main/proposals', 'tree-or-directory'],
        ['https://github.com/org/repo', 'unsupported'],
        ['https://github.com/org/repo/issues/12', 'unsupported'],
        [`https://github.com/${SGP_REPO}/blob/main/proposals/sgp-0001-solana-constitution.txt`, 'not-markdown'],
        [`${VALID_SGP}?plain=1`, 'query-or-fragment'],
        [`${VALID_SGP}#L10`, 'query-or-fragment'],
    ])('rejects %j with code %s', (url, code) => {
        const result = validateProposalUrl(url);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain(code);
    });

    // These resolve fine in a browser but are rejected by the on-chain validator, so accepting
    // them would only surface as an opaque custom program error at transaction time.
    it.each([
        [`https://www.github.com/${SGP_REPO}/blob/main/proposals/sgp-0001-x.md`],
        [`https://raw.githubusercontent.com/${SGP_REPO}/main/proposals/sgp-0001-x.md`],
    ])('rejects %j because the program requires an exact github.com prefix', url => {
        const result = validateProposalUrl(url);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('not-github');
    });

    it('rejects github.com /raw/ URLs even when they are commit-pinned', () => {
        const result = validateProposalUrl(
            `https://github.com/${SGP_REPO}/raw/${SHA}/proposals/sgp-0001-solana-constitution.md`,
        );
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('rejected-on-chain');
        expect(result.errors.map(error => error.message).join(' ')).toContain('canonical /blob');
    });

    it.each([
        [`https://github.com/${SGP_REPO}/blob/main/proposals/sgp-0001%20x.md`, 'character'],
        [`https://github.com/${SGP_REPO}/blob/main/a/b/c/d/e/f/g/h/sgp-0001-x.md`, 'segments'],
    ])('rejects %j as incompatible with the on-chain grammar', url => {
        const result = validateProposalUrl(url);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('rejected-on-chain');
    });

    it.each([
        `https://github.com/${SGP_REPO}/blob/main/proposals/sgp-0001-café.md`,
        `https://github.com/${SGP_REPO}/blob/main/proposals/sgp-0001-测试.md`,
        `https://github.com/${SGP_REPO}/blob/main/proposals/sgp-0001-а.md`,
    ])('rejects Unicode path characters that the program rejects: %s', url => {
        const result = validateProposalUrl(url);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('rejected-on-chain');
        expect(result.errors.map(error => error.message).join(' ')).toContain('ASCII');
    });

    it('uses the configured description limit, including its exact boundary', () => {
        const url = `https://github.com/${SGP_REPO}/blob/${SHA}/proposals/${'a'.repeat(200)}.md`;
        expect(validateProposalUrl(url, 500).ok).toBe(true);
        expect(validateProposalUrl(url, url.length).ok).toBe(true);
        const result = validateProposalUrl(url, 200);
        expect(result.errors).toContainEqual({
            code: 'too-long',
            message: 'The link must be at most 200 bytes.',
        });
    });

    it('gives pull request links actionable guidance', () => {
        const { errors } = validateProposalUrl(`https://github.com/${SGP_REPO}/pull/3`);
        expect(errors[0].message).toContain('pull request');
        expect(errors[0].message).toContain('blob/<commit-sha>');
    });
});

describe('validateProposalUrl - warnings', () => {
    it('rejects a branch ref', () => {
        const result = validateProposalUrl(MUTABLE_SGP);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('not-commit-sha');
    });

    it('rejects repositories other than solana-governance-proposals', () => {
        const result = validateProposalUrl(`https://github.com/someone/fork/blob/${SHA}/proposals/sgp-0002-x.md`);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('not-allowed-repo');
    });

    it('rejects legacy SIMD repository links', () => {
        const result = validateProposalUrl(`https://github.com/${SIMD_REPO}/blob/main/proposals/0022-multi-stake.md`);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('not-allowed-repo');
    });

    it('rejects raw path traversal even though URL parsing normalizes it', () => {
        const result = validateProposalUrl(`https://github.com/${SGP_REPO}/../../attacker/repo/blob/ref/0022-x.md`);
        expect(result.ok).toBe(false);
        expect(codes(result.errors)).toContain('rejected-on-chain');
    });

    it('warns when the filename carries no proposal number', () => {
        const result = validateProposalUrl(`https://github.com/${SGP_REPO}/blob/${SHA}/proposals/notes.md`);
        expect(result.ok).toBe(true);
        expect(codes(result.warnings)).toContain('unrecognized-filename');
    });
});

describe('assertValidProposalUrl', () => {
    it('does not throw for a valid link', () => {
        expect(() => assertValidProposalUrl(VALID_SGP, 500)).not.toThrow();
    });

    it('throws the first error message for a pull request link', () => {
        expect(() => assertValidProposalUrl(`https://github.com/${SGP_REPO}/pull/3`, 500)).toThrow(/pull request/);
    });
});
