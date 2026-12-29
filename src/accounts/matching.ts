// Workspace disagreement is a hard exclusion, even for the same personal email.
interface Identity { accountId: string | null; userId: string | null; email: string | null }

function rank(a: Identity, b: Identity) {
  const workspace = !!a.accountId && !!b.accountId;
  if (workspace && a.accountId !== b.accountId) return 0;
  const user = a.userId && a.userId === b.userId;
  const email = a.email && a.email === b.email;
  if (workspace) return user ? 5 : email ? 4 : 1;
  return user ? 3 : email ? 2 : 0;
}

// Import uses recency for ties. Desktop reconciliation prefers the active
// profile among equally strong matches, never a weaker identity.
export function chooseIdentity<T extends {isActive: boolean; updatedAt: string}>(
  rows: T[], target: Identity, preference: 'recent' | 'active', identify: (row: T) => Identity,
) {
  let winner = { index: -1, rank: 0, count: 0 };
  rows.forEach((row, index) => {
    const score = rank(identify(row), target);
    if (!score || score < winner.rank) return;
    if (score > winner.rank) {
      winner = { index, rank: score, count: 1 };
      return;
    }
    winner.count++;
    const previous = rows[winner.index];
    if (preference === 'active' && previous.isActive) return;
    if ((preference === 'active' && row.isActive) || row.updatedAt > previous.updatedAt) winner.index = index;
  });
  return winner;
}
