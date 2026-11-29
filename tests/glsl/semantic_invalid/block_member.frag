#version 150
// expect-validation: unknown-member
uniform U { float value; } u;
void main(){ u.missing; }
