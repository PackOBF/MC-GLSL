#version 150
// expect-validation: duplicate-parameter
void helper(int a, int a) {}
void main() {}
