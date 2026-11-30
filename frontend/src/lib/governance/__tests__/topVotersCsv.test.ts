import type { TopVoterRecord } from '@/types';

import { createTopVotersCsv } from '../topVotersCsv';

const voter: TopVoterRecord = {
    id: 'validator-1',
    validatorName: 'Validator, "North"\nNode',
    validatorIdentity: 'validator-address',
    validatorVoteAddress: 'validator-vote-address',
    stakeAccount: 'stake-address',
    stakedLamports: 1_500_000_000n,
    votePercentage: 12.5,
    voteTimestamp: '2026-08-28T12:34:56.000Z',
    voteData: {
        forVotesBp: 7_500n,
        againstVotesBp: 2_000n,
        abstainVotesBp: 500n,
    },
    accentColor: '#000',
    walletType: 'staker',
};

describe('createTopVotersCsv', () => {
    const header =
        'Validator Name,Validator Identity,Voted As,Stake Account,Staked Lamports,For (%),Against (%),Abstain (%),Vote Percentage,Vote Timestamp';
    const rowSuffix = ',validator-address,staker,stake-address,1500000000,75,20,5,12.5,2026-08-28T12:34:56.000Z';

    it('serializes voter details and escapes RFC 4180 special characters', () => {
        expect(createTopVotersCsv([voter])).toBe(
            [
                header,
                '"Validator, ""North""\nNode",validator-address,staker,stake-address,1500000000,75,20,5,12.5,2026-08-28T12:34:56.000Z',
            ].join('\r\n'),
        );
    });

    it('uses an empty stake-account cell for validator votes', () => {
        expect(
            createTopVotersCsv([{ ...voter, walletType: 'validator', stakeAccount: undefined }]).split('\r\n')[1],
        ).toContain('validator,,1500000000');
    });

    it("quotes a validator name with a semicolon so Excel can't split a formula into its own cell", () => {
        expect(createTopVotersCsv([{ ...voter, validatorName: 'Acme;=1+1;' }])).toBe(
            `${header}\r\n"Acme;=1+1;"${rowSuffix}`,
        );
    });

    it.each([
        ['=1+1', "'=1+1"],
        ['+1+1', "'+1+1"],
        ['-1+1', "'-1+1"],
        ['@SUM(A1)', "'@SUM(A1)"],
        [' =1+1', "' =1+1"],
        ['\t=1+1', "'\t=1+1"],
        ['\r=1+1', '"\'\r=1+1"'],
        ['\n=1+1', '"\'\n=1+1"'],
        ['\0=1+1', "'\0=1+1"],
        ['＝1+1', "'＝1+1"],
        ['＋1+1', "'＋1+1"],
        ['－1+1', "'－1+1"],
        ['＠SUM(A1)', "'＠SUM(A1)"],
    ])('neutralizes spreadsheet formula prefix in validator name %s', (validatorName, escapedName) => {
        expect(createTopVotersCsv([{ ...voter, validatorName }])).toBe(`${header}\r\n${escapedName}${rowSuffix}`);
    });
});
