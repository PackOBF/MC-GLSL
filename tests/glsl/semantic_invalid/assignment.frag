#version 150
// expect-validation: type-mismatch
void main(){ int a = 0; a = true; }
