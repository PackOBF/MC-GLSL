#version 150
// expect-validation: unknown-member
struct S { float value; };
void main(){ S s = S(0.0); s.missing; }
