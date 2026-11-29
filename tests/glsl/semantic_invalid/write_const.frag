#version 150
// expect-validation: not-an-lvalue
void main(){ const int a = 0; a++; }
