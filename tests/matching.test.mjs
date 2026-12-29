import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chooseIdentity } from '../src/accounts/matching.ts';

const target = {accountId:'personal',userId:'alpha',email:'alpha@example.invalid'};
const pick = (rows, preference='active') => chooseIdentity(rows,target,preference,row=>row);
const first = {...target,isActive:true,updatedAt:'2026-01-01'};
const next = {...first,isActive:false,updatedAt:'2026-03-01'};
test('same user in a separate workspace cannot match', () => {
  assert.equal(pick([{...first,accountId:'team'}]).index,-1);
});
test('a stronger identity outranks the current selection', () => {
  assert.deepEqual(pick([{...first,userId:null},next]),{index:1,rank:5,count:1});
});
test('imports and live reconciliation resolve ambiguous matches differently', () => {
  assert.deepEqual(pick([first,next]),{index:0,rank:5,count:2});
  assert.deepEqual(pick([first,next],'recent'),{index:1,rank:5,count:2});
});
