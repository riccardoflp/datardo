import { describe, expect, it } from 'vitest';
import * as listRoles from '../../../src/features/user/list-roles';
import { privilegeSummary } from '../../../src/features/user/privilege-summary';
import { local, recorded } from './context';

describe('user.list-roles', () => {
  it('lists the role created among the custom roles, with the summary shop.orders: find', () => {
    const read = listRoles.parse([recorded('rolesInfo-shop')], { connection: local.id, database: 'shop' });
    const reader = read.kind === 'roles' ? read.roles.find((role) => role.role === 'reader') : undefined;
    expect(reader?.isBuiltin).toBe(false);
    expect(reader === undefined ? '' : privilegeSummary(reader)).toBe('shop.orders: find');
  });
});
